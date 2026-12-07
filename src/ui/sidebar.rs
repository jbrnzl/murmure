use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenu, ContextMenuExt, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, InteractiveElementExt as _, h_flex, v_flex};
use gpui_kit::{
    Anchor, Animation, AnimationExt as _, AnyElement, BoxShadow, Context, Div, ElementId, Empty,
    FontWeight, Hsla, Pixels, SharedString, SpringAnimation, Stateful, Window, div, ease_out_quint,
    point, prelude::*, px, sampled_easing,
};

use super::motion::{BOUNCE, DRIFT, SNAP, rise, roll};
use super::shell::{AppShell, NewConversation, OpenSettings, RoomAction, ToggleSidebar};
use super::widgets::{
    ROW_HEIGHT, ROW_RADIUS, hint_for, icon_button, list_row, list_row_text, shade, shortcut,
    soft_shadow, with_presence,
};
use crate::model::{Room, Space, Trust};
use crate::theme::{HEADER_HEIGHT, Palette, SIDEBAR_DEFAULT_WIDTH};

pub(super) struct ResizeSidebar;

const EDGE: Pixels = px(12.);
const FILTER_HEIGHT: Pixels = px(30.);
const FILTER_TOP: Pixels = px(12.);
const DOCK_PAD: Pixels = px(5.);
const DOCK_BUTTON: Pixels = px(44.);
const DOCK_GAP: Pixels = px(2.);
const DOCK_BOTTOM: Pixels = px(16.);
const FACE: Pixels = px(42.);
const PILE: usize = 5;
const DISC: Pixels = px(14.);
const PILE_RING: Pixels = px(1.5);
const PILE_STEP: Pixels = px(9.);
const CHIP_HEIGHT: Pixels = px(24.);
const CHIP_PAD: Pixels = px(5.);
const GLOW: Duration = Duration::from_millis(520);
const STACK_HEIGHT: Pixels = px(46.);
const STACK_GAP: Pixels = px(6.);
const STACK_INSET: Pixels = px(9.);
const STAGGER: Duration = Duration::from_millis(80);

struct Pile {
    landed: f32,
    count: usize,
    glows: Vec<(Hsla, f32)>,
    turning: bool,
    span: Duration,
}

fn glow(since_landing: f32) -> f32 {
    let time = since_landing / GLOW.as_secs_f32();
    if time <= 0. || time >= 1. {
        return 0.;
    }
    (time / 0.15).min(1.) * (1. - time).powi(2)
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Filter {
    #[default]
    All,
    Unread,
    People,
    Rooms,
}

impl Filter {
    const EVERY: [Filter; 4] = [Filter::All, Filter::Unread, Filter::People, Filter::Rooms];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Unread => "Unread",
            Filter::People => "People",
            Filter::Rooms => "Rooms",
        }
    }

    fn shows(self, direct: bool, unread: bool) -> bool {
        match self {
            Filter::All => true,
            Filter::Unread => unread,
            Filter::People => direct,
            Filter::Rooms => !direct,
        }
    }
}

fn is_unread(room: &Room) -> bool {
    room.unread > 0 || room.highlight
}

impl AppShell {
    pub(super) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = Palette::of(cx);
        let width = px(self.prefs.sidebar_width);
        let filter = self.filter;
        let list_turn = self.list_turn;
        let stacked = self.prefs.stack_muted;
        let listed: Vec<&Room> = self
            .rooms
            .iter()
            .filter(|room| {
                let selected = self.selected.as_ref() == Some(&room.id);
                // The open conversation stays listed once it is read.
                self.in_space(room) && filter.shows(room.direct, is_unread(room) || selected)
            })
            .collect();
        let count = listed.iter().filter(|room| room.muted).count();
        let faces = count.min(PILE);
        let last = count.saturating_sub(1).min(PILE);
        let (flight, spring) = sampled_easing(DRIFT, 0.002);
        let span = flight + STAGGER * last as u32;
        let tail = if stacked { GLOW } else { Duration::ZERO };
        let turn = self
            .stack_turned
            .map(|at| at.elapsed())
            .filter(|elapsed| *elapsed < span + tail);
        if turn.is_some() {
            window.request_animation_frame();
        }
        // How far a muted row is back in the list: 0 in the pile, 1 in its place.
        let level = |order: usize| {
            let Some(elapsed) = turn else {
                return if stacked { 0. } else { 1. };
            };
            let order = order.min(last);
            let wait = STAGGER * if stacked { last - order } else { order } as u32;
            let moved = spring(elapsed.saturating_sub(wait).as_secs_f32() / flight.as_secs_f32())
                .clamp(0., 1.);
            if stacked { 1. - moved } else { moved }
        };
        let pile_left = self.pile_left.get() + CHIP_PAD;
        let mut pile = Pile {
            landed: 0.,
            count: 0,
            glows: Vec::new(),
            turning: turn.is_some(),
            span,
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut muted: Vec<&Room> = Vec::new();
        let mut shown = 0;
        let mut above = 0.;
        let mut chosen = None;
        for invitation in &self.invites.list {
            if !filter.shows(invitation.direct, true) {
                continue;
            }
            if self.selected.as_ref() == Some(&invitation.id) {
                chosen = Some((above, 1.));
            }
            let id = SharedString::from(format!("in-{list_turn}-{}", invitation.id));
            let row = self.render_invitation_row(invitation, &palette, cx);
            rows.push(rise(id, shown, row).into_any_element());
            shown += 1;
            above += 1.;
        }
        for room in listed {
            let selected = self.selected.as_ref() == Some(&room.id);
            let id = SharedString::from(format!("in-{list_turn}-{}", room.id));
            if !room.muted {
                if selected {
                    chosen = Some((above, 1.));
                }
                let row = self.render_room(room, false, &palette, cx);
                rows.push(rise(id, shown, row).into_any_element());
                shown += 1;
                above += 1.;
                continue;
            }
            let order = muted.len();
            let open = level(order);
            let away = 1. - open;
            let flying = turn.is_some() && order < PILE;
            if selected && open > 0. {
                chosen = Some((above, open));
            }
            if open < 0.5 {
                pile.count += 1;
            }
            let mut flyer = None;
            if order < PILE {
                pile.landed += away;
                let tone = self.media.tone(room.avatar.as_ref());
                let colour = tone.unwrap_or_else(|| shade(&room.id));
                if let Some(elapsed) = turn.filter(|_| stacked) {
                    let landing = STAGGER * (last - order.min(last)) as u32 + flight.mul_f32(0.4);
                    let lit = glow(elapsed.as_secs_f32() - landing.as_secs_f32());
                    if lit > 0. {
                        pile.glows.push((colour, lit));
                    }
                }
                if flying {
                    let size = DISC + (FACE - DISC) * open;
                    let radius = if room.direct {
                        size
                    } else {
                        size * (0.5 - 0.2 * open)
                    };
                    let home = (ROW_HEIGHT - FACE) / 2. - PILE_RING;
                    let pile_x = pile_left + PILE_STEP * (faces - 1 - order) as f32;
                    let pile_y = (STACK_HEIGHT - DISC) / 2.
                        - PILE_RING
                        - STACK_HEIGHT
                        - STACK_GAP
                        - ROW_HEIGHT * above;
                    let face = self
                        .media
                        .portrait(room.avatar.as_ref(), &room.name, size, radius);
                    let face = if tone.is_some() {
                        face
                    } else {
                        div()
                            .rounded(radius)
                            .bg(colour.opacity(away))
                            .child(face.opacity(open))
                    };
                    // Sideways first, then up: the face leaves its row on a curve.
                    flyer = Some(
                        div()
                            .absolute()
                            .left(home + (pile_x - home) * away.powf(0.75))
                            .top(home + (pile_y - home) * away.powf(1.5))
                            .p(PILE_RING)
                            .rounded(radius + PILE_RING)
                            .bg(palette.raised.opacity(away))
                            .child(face),
                    );
                }
            }
            let row = rise(id, shown, self.render_room(room, flying, &palette, cx));
            rows.push(
                div()
                    .relative()
                    .child(
                        div()
                            .overflow_hidden()
                            .h(ROW_HEIGHT * open)
                            .opacity(open * open)
                            .child(row),
                    )
                    .children(flyer)
                    .into_any_element(),
            );
            muted.push(room);
            if open > 0. {
                shown += 1;
            }
            above += open;
        }
        let empty = (shown == 0 && muted.is_empty()).then(|| match filter {
            Filter::Unread => "Nothing unread.",
            _ if self.space().is_some() => "No conversation in this space.",
            _ => "No conversation yet.",
        });
        let stack = (!muted.is_empty())
            .then(|| self.render_muted_stack(&muted, pile, &palette, window, cx));
        let highlight = chosen.map(|(above, open)| {
            let bar = div()
                .absolute()
                .left_0()
                .right_0()
                .h(ROW_HEIGHT * open)
                .opacity(open)
                .rounded(ROW_RADIUS)
                .bg(palette.raised)
                .border_1()
                .border_color(palette.raised_border)
                .shadow(soft_shadow());
            let top = ROW_HEIGHT * above;
            // The rows above move every frame while the pile turns, so the bar is placed, not sprung.
            if turn.is_some() {
                return bar.top(top).into_any_element();
            }
            bar.with_spring(
                "row-highlight",
                SpringAnimation::new(SNAP).to(top),
                |this, top| this.top(top),
            )
            .into_any_element()
        });
        let docked = !self.spaces.is_empty();

        let sidebar = v_flex()
            .relative()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .child(
                self.drag_region("sidebar-top", cx)
                    .flex_shrink_0()
                    .h(HEADER_HEIGHT),
            )
            .child(self.render_title(&palette, window, cx))
            .child(self.render_search(&palette, cx))
            .child(self.render_filters(&palette, window, cx))
            .child(
                v_flex()
                    .id("room-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(EDGE)
                    .pb(if docked {
                        DOCK_BOTTOM * 2. + DOCK_BUTTON + DOCK_PAD * 2.
                    } else {
                        EDGE
                    })
                    .when(self.trust == Trust::Unverified, |this| {
                        this.child(
                            h_flex()
                                .id("verify-session")
                                .flex_shrink_0()
                                .gap_2()
                                .h(px(38.))
                                .px_3()
                                .mb_1()
                                .rounded_full()
                                .bg(palette.control)
                                .hover(|style| style.bg(palette.selected))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_verify(window, cx)),
                                )
                                .child(
                                    Icon::new(IconName::ShieldAlert)
                                        .size_3p5()
                                        .text_color(palette.danger),
                                )
                                .child("Verify this session"),
                        )
                    })
                    .children(self.render_notifications_hint(&palette, cx))
                    .children(stack)
                    .child(
                        v_flex()
                            .relative()
                            .flex_shrink_0()
                            .children(highlight)
                            .children(rows),
                    )
                    .when_some(empty, |this, empty| {
                        this.child(
                            div()
                                .px_2p5()
                                .pt_3()
                                .text_color(palette.text_faint)
                                .child(empty),
                        )
                    }),
            )
            .when(docked, |this| {
                this.child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(DOCK_BOTTOM)
                        .px(EDGE)
                        .justify_center()
                        .child(self.render_dock(&palette, cx)),
                )
            });

        if !self.sidebar_toggled {
            return sidebar.into_any_element();
        }
        div()
            .id("sidebar-slot")
            .flex()
            .flex_shrink_0()
            .justify_end()
            .overflow_hidden()
            .child(sidebar)
            .with_animation(
                "sidebar-in",
                Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                move |this, delta| this.w(width * delta).opacity(delta),
            )
            .into_any_element()
    }

    pub(super) fn render_sidebar_handle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(self.sidebar_width() - px(4.))
            .w(px(8.))
            .occlude()
            .cursor_col_resize()
            .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| Empty))
            .on_double_click(
                cx.listener(|this, _, _, cx| this.resize_sidebar(SIDEBAR_DEFAULT_WIDTH, cx)),
            )
    }

    pub(super) fn render_sidebar_toggle(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = if self.prefs.sidebar_hidden {
            "Show sidebar"
        } else {
            "Hide sidebar"
        };
        icon_button("toggle-sidebar", IconName::PanelLeft, palette)
            .absolute()
            .top(px(10.))
            // Sits after the window buttons, which macOS draws on the left.
            .left(px(if cfg!(target_os = "macos") { 78. } else { 10. }))
            .tooltip(hint_for(label, ToggleSidebar))
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx)),
            )
    }

    fn room_menu(
        &self,
        element: Stateful<Div>,
        room: &Room,
        cx: &mut Context<Self>,
    ) -> ContextMenu<Stateful<Div>> {
        let shell = cx.weak_entity();
        let room_id = room.id.clone();
        let favourite = room.favourite;
        let muted = room.muted;
        let unread = is_unread(room);
        element.context_menu(move |menu, _, _| {
            let item = |label: &'static str, icon: IconName, action: RoomAction| {
                let (shell, room_id) = (shell.clone(), room_id.clone());
                PopupMenuItem::new(label)
                    .icon(icon)
                    .on_click(move |_, window, cx| {
                        let _ = shell.update(cx, |this, cx| {
                            this.run_room_action(&room_id, action, window, cx)
                        });
                    })
            };
            menu.when(unread, |menu| {
                menu.item(item(
                    "Mark as read",
                    IconName::CheckCheck,
                    RoomAction::MarkRead,
                ))
            })
            .item(if favourite {
                item(
                    "Remove from favourites",
                    IconName::StarOff,
                    RoomAction::SetFavourite(false),
                )
            } else {
                item(
                    "Add to favourites",
                    IconName::Star,
                    RoomAction::SetFavourite(true),
                )
            })
            .item(if muted {
                item("Unmute", IconName::Bell, RoomAction::SetMuted(false))
            } else {
                item("Mute", IconName::BellOff, RoomAction::SetMuted(true))
            })
            .item(item("Copy link", IconName::Link, RoomAction::CopyLink))
            .separator()
            .item(item("Leave conversation…", IconName::LogOut, RoomAction::Leave).danger())
        })
    }

    fn render_title(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            raised,
            raised_border,
            selected,
            ..
        } = *palette;
        let name = self
            .space()
            .map_or("Home".into(), |space| space.name.clone());
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .h(px(40.))
            .pl(px(22.))
            .pr(px(14.))
            .child(
                roll("space-title", name, px(36.), window, cx)
                    .flex_1()
                    .text_size(px(27.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(self.render_account(cx))
            .child(
                div()
                    .id("new-chat")
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded_full()
                    .bg(raised)
                    .border_1()
                    .border_color(raised_border)
                    .shadow(soft_shadow())
                    .active(|style| style.bg(selected))
                    .tooltip(hint_for("New conversation", NewConversation))
                    .on_click(cx.listener(|this, _, window, cx| this.open_layer("@", window, cx)))
                    .child(Icon::new(IconName::Pencil).size(px(15.))),
            )
    }

    fn render_search(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        div().flex_shrink_0().px(EDGE).pt(px(14.)).child(
            h_flex()
                .id("search")
                .h(px(36.))
                .px(px(13.))
                .gap_2()
                .rounded_full()
                .bg(control)
                .hover(|style| style.bg(selected))
                .text_color(palette.text_muted)
                .on_click(cx.listener(|this, _, window, cx| this.open_layer("", window, cx)))
                .child(Icon::new(IconName::Search).size_3p5())
                .child(div().flex_1().text_size(px(14.)).child("Search"))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_faint)
                        .child(shortcut("K")),
                ),
        )
    }

    fn render_filters(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        let unread = self.invites.list.len()
            + self
                .rooms
                .iter()
                .filter(|room| self.in_space(room) && is_unread(room))
                .count();
        let current = Filter::EVERY
            .iter()
            .position(|filter| *filter == self.filter)
            .unwrap_or_default();
        // The thumb is the first child, so the pills start at the second slot.
        let place = {
            let slots = self.filter_slots.borrow();
            slots
                .get(current + 1)
                .zip(slots.get(1))
                .map(|(slot, first)| (EDGE + slot.left() - first.left(), slot.size.width))
        };
        let thumb = div().absolute().top(FILTER_TOP).h(FILTER_HEIGHT);
        // Mounted once the pills are measured, as a spring starts at its first target.
        let thumb = match place {
            Some((left, wide)) => thumb
                .rounded_full()
                .bg(palette.ink)
                .with_spring(
                    "filter-thumb",
                    SpringAnimation::new(SNAP).to(left),
                    |this, left| this.left(left),
                )
                .with_spring(
                    "filter-thumb-width",
                    SpringAnimation::new(SNAP).to(wide),
                    |this, wide| this.map_element(|this| this.w(wide)),
                )
                .into_any_element(),
            None => thumb.into_any_element(),
        };
        let mut count = (unread > 0).then(|| {
            roll("unread-count", unread.to_string(), px(18.), window, cx)
                .font_weight(FontWeight::SEMIBOLD)
        });
        let slots = self.filter_slots.clone();
        h_flex()
            .relative()
            .flex_shrink_0()
            .gap(px(6.))
            .px(EDGE)
            .pt(FILTER_TOP)
            .pb_2()
            .on_children_prepainted(move |bounds, window, _| {
                if *slots.borrow() != bounds {
                    *slots.borrow_mut() = bounds;
                    window.request_animation_frame();
                }
            })
            .child(thumb)
            .children(Filter::EVERY.into_iter().map(|filter| {
                let active = self.filter == filter;
                h_flex()
                    .id(filter.label())
                    .flex_shrink_0()
                    .gap(px(5.))
                    .h(FILTER_HEIGHT)
                    .px_3()
                    .rounded_full()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|this| {
                        if !active {
                            this.bg(control)
                                .text_color(palette.text_muted)
                                .hover(|style| style.bg(selected))
                        } else if place.is_some() {
                            this.text_color(palette.on_ink)
                        } else {
                            this.bg(palette.ink).text_color(palette.on_ink)
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.filter != filter {
                            this.filter = filter;
                            this.list_turn += 1;
                            cx.notify();
                        }
                    }))
                    .child(filter.label())
                    .when(filter == Filter::Unread, |this| {
                        this.children(count.take().map(|count| {
                            count.when(!active, |this| this.text_color(palette.accent))
                        }))
                    })
            }))
    }

    fn turn_stack(&mut self, span: Duration, cx: &mut Context<Self>) {
        let now = Instant::now();
        // A turn reversed midway resumes from where the faces are.
        let left = self
            .stack_turned
            .map_or(Duration::ZERO, |at| span.saturating_sub(now - at));
        self.stack_turned = (!cx.reduce_motion()).then_some(now - left);
        self.prefs.stack_muted = !self.prefs.stack_muted;
        self.save_prefs(cx);
    }

    fn render_muted_stack(
        &self,
        muted: &[&Room],
        pile: Pile,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Palette {
            raised,
            raised_border,
            control,
            text_muted,
            ..
        } = *palette;
        let on = self.prefs.stack_muted;
        let unread = muted.iter().any(|room| is_unread(room));
        let mention = muted.iter().any(|room| room.highlight);
        let disc = DISC + PILE_RING * 2.;
        let discs = if pile.turning {
            let width = disc * pile.landed.min(1.) + PILE_STEP * (pile.landed - 1.).max(0.);
            div().flex_shrink_0().w(width).h(disc)
        } else {
            // Reversed, so the face of the first row sits last and under the others.
            h_flex()
                .flex_row_reverse()
                .children(muted.iter().take(PILE).enumerate().map(|(index, room)| {
                    let picture = room.avatar.as_ref();
                    div()
                        .flex_shrink_0()
                        .p(PILE_RING)
                        .rounded_full()
                        .bg(raised)
                        .when(index > 0, |this| this.mr(PILE_STEP - disc))
                        .child(match self.media.tone(picture) {
                            Some(_) => self.media.portrait(picture, &room.name, DISC, DISC),
                            None => div().size(DISC).rounded_full().bg(shade(&room.id)),
                        })
                }))
        };
        let chip = (on || pile.turning).then(|| {
            h_flex()
                .flex_shrink_0()
                .gap(px(5.))
                .h(CHIP_HEIGHT)
                .pl(CHIP_PAD)
                .pr(px(8.))
                .rounded_full()
                .bg(control)
                .opacity(pile.landed.min(1.))
                .shadow(
                    pile.glows
                        .iter()
                        .map(|(colour, lit)| BoxShadow {
                            color: colour.opacity(0.7 * lit),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(26.),
                            spread_radius: px(5.),
                            inset: false,
                        })
                        .collect(),
                )
                .child(discs)
                .child(
                    roll("muted-count", pile.count.to_string(), px(16.), window, cx)
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_muted),
                )
                .when(unread, |this| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .size(px(6.))
                            .rounded_full()
                            .bg(if mention { palette.accent } else { text_muted }),
                    )
                })
        });
        let span = pile.span;
        let stack = h_flex().min_w_0().children(chip);
        let pile_left = self.pile_left.clone();
        let knob = div()
            .absolute()
            .top(px(2.))
            .size(px(18.))
            .rounded_full()
            .bg(palette.on_ink)
            .with_spring(
                "muted-knob",
                SpringAnimation::new(BOUNCE).to(px(if on { 18. } else { 2. })),
                |this, left| this.left(left),
            );

        h_flex()
            .on_children_prepainted(move |bounds, window, _| {
                let left = bounds[2].left() - bounds[0].left() + STACK_INSET;
                if pile_left.replace(left) != left {
                    window.request_animation_frame();
                }
            })
            .id("stack-muted")
            .flex_shrink_0()
            .gap_2()
            .h(STACK_HEIGHT)
            .pl(px(8.))
            .pr_3()
            .mb(STACK_GAP)
            .rounded_full()
            .bg(raised)
            .border_1()
            .border_color(raised_border)
            .shadow(soft_shadow())
            .on_click(cx.listener(move |this, _, _, cx| this.turn_stack(span, cx)))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded_full()
                    .bg(control)
                    .child(
                        Icon::new(IconName::BellOff)
                            .size(px(14.))
                            .text_color(text_muted),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Muted"),
            )
            .child(stack)
            .child(div().flex_1())
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(38.))
                    .h(px(22.))
                    .rounded_full()
                    .bg(palette.ink.opacity(if on { 1. } else { 0.2 }))
                    .child(knob),
            )
            .into_any_element()
    }

    fn render_room(
        &self,
        room: &Room,
        lifted: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&room.id);
        let unread = is_unread(room);
        let room_id = room.id.clone();
        let line = || div().flex_1().min_w_0().truncate();
        let preview = match self.draft_preview(&room.id) {
            Some(draft) => h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.draft)
                        .child("Draft:"),
                )
                .child(line().text_color(palette.text_muted).child(draft)),
            None if room.preview.is_empty() => line()
                .text_color(palette.text_faint)
                .child(room.subtitle.clone()),
            None => line()
                .text_color(if unread {
                    palette.text
                } else {
                    palette.text_muted
                })
                .child(room.preview.clone()),
        };
        let detail = div()
            .child(preview)
            .when(unread, |this| {
                let count = room.unread.max(1);
                let quiet = room.muted && !room.highlight;
                this.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .rounded_full()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .map(|this| {
                            if quiet {
                                this.bg(palette.selected).text_color(palette.text_muted)
                            } else {
                                this.bg(palette.accent).text_color(palette.on_accent)
                            }
                        })
                        .child(if room.highlight {
                            format!("@ {count}")
                        } else {
                            count.to_string()
                        }),
                )
            })
            .when(room.muted, |this| {
                this.child(
                    Icon::new(IconName::BellOff)
                        .flex_shrink_0()
                        .size(px(11.))
                        .text_color(palette.text_faint),
                )
            })
            .when(room.favourite, |this| {
                this.child(
                    Icon::new(IconName::Pin)
                        .flex_shrink_0()
                        .size(px(11.))
                        .text_color(palette.text_faint),
                )
            });

        let row = list_row(ElementId::from(room.id.clone()), selected, palette)
            .on_click(cx.listener(move |this, _, _, cx| this.select_room(room_id.clone(), cx)))
            .child(if lifted {
                div().flex_shrink_0().size(FACE)
            } else {
                let face = self
                    .media
                    .avatar(room.avatar.as_ref(), &room.name, FACE, room.direct);
                let behind = if selected {
                    palette.raised
                } else {
                    palette.wash.opacity(1.)
                };
                with_presence(face, room.presence, FACE, behind, palette)
            })
            .child(list_row_text(
                room.name.clone(),
                room.time.clone(),
                unread,
                detail,
                palette,
            ));
        self.room_menu(row, room, cx)
    }

    fn render_account(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (name, user_id) = self
            .account
            .as_ref()
            .map(|account| (account.display_name.clone(), account.user_id.clone()))
            .unwrap_or_default();
        let picture = self
            .account
            .as_ref()
            .and_then(|account| account.avatar.as_ref());
        let shell = cx.weak_entity();

        Button::new("account")
            .ghost()
            .rounded_full()
            .size(px(34.))
            .p_0()
            .child(self.media.avatar(picture, &name, px(28.), true))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (shell, settings) = (shell.clone(), shell.clone());
                menu.label(name.clone())
                    .label(user_id.clone())
                    .separator()
                    .item(
                        PopupMenuItem::new("Settings…")
                            .icon(IconName::Settings)
                            .on_click(move |_, window, cx| {
                                let _ = settings.update(cx, |this, cx| {
                                    this.open_settings(&OpenSettings, window, cx)
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Sign out…")
                            .icon(IconName::LogOut)
                            .danger()
                            .on_click(move |_, window, cx| {
                                let _ =
                                    shell.update(cx, |this, cx| this.confirm_sign_out(window, cx));
                            }),
                    )
            })
    }

    fn render_dock(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = self
            .active_space
            .as_ref()
            .and_then(|active| self.spaces.iter().position(|space| &space.id == active))
            .map_or(0, |index| index + 1);
        let puck = div()
            .absolute()
            .top(DOCK_PAD)
            .size(DOCK_BUTTON)
            .rounded_full()
            .bg(palette.ink)
            .with_spring(
                "dock-puck",
                SpringAnimation::new(BOUNCE)
                    .to(DOCK_PAD + (DOCK_BUTTON + DOCK_GAP) * current as f32),
                |this, left| this.left(left),
            );
        let spaces: Vec<_> = self
            .spaces
            .iter()
            .map(|space| self.space_button(Some(space), palette, cx))
            .collect();
        h_flex()
            .id("spaces")
            .relative()
            .occlude()
            .max_w_full()
            .overflow_x_scroll()
            .gap(DOCK_GAP)
            .p(DOCK_PAD)
            .rounded_full()
            .bg(palette.raised)
            .border_1()
            .border_color(palette.raised_border)
            .shadow(soft_shadow())
            .child(puck)
            .child(self.space_button(None, palette, cx))
            .children(spaces)
    }

    fn space_button(
        &self,
        space: Option<&Space>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = space.map(|space| space.id.clone());
        let active = self.active_space == id;
        let name: SharedString =
            space.map_or("All conversations".into(), |space| space.name.clone());
        let button = div()
            .id(ElementId::from(id.clone().unwrap_or("all-spaces".into())))
            .relative()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .size(DOCK_BUTTON)
            .rounded_full()
            .when(!active, |this| {
                this.opacity(0.5).hover(|style| style.opacity(1.))
            })
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.select_space(id.clone(), cx)));

        match space {
            Some(space) => button.child(
                self.media
                    .avatar(space.avatar.as_ref(), &space.name, px(30.), true)
                    .when(active, |this| this.text_color(palette.on_ink)),
            ),
            None => button.child(
                Icon::new(IconName::House)
                    .size(px(19.))
                    .text_color(if active { palette.on_ink } else { palette.text }),
            ),
        }
    }
}
