mod flavor;
mod matrix;
mod model;
mod notify;
mod player;
mod prefs;
mod theme;
mod ui;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    Bounds, KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    actions, point, prelude::*, px, size,
};

use ui::{
    AppShell, CancelCompose, FindInConversation, NewConversation, OpenSettings, ToggleInfo,
    ToggleLayer, ToggleSidebar,
};

actions!(murmure, [Quit]);

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.set_app_identity(flavor::APP_ID, flavor::APP_NAME);

            let mac = cfg!(target_os = "macos");
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new(if mac { "cmd-k" } else { "ctrl-k" }, ToggleLayer, None),
                KeyBinding::new(if mac { "cmd-n" } else { "ctrl-n" }, NewConversation, None),
                KeyBinding::new(if mac { "cmd-s" } else { "ctrl-s" }, ToggleSidebar, None),
                KeyBinding::new(if mac { "cmd-i" } else { "ctrl-i" }, ToggleInfo, None),
                KeyBinding::new(if mac { "cmd-," } else { "ctrl-," }, OpenSettings, None),
                KeyBinding::new(
                    if mac { "cmd-f" } else { "ctrl-f" },
                    FindInConversation,
                    None,
                ),
                KeyBinding::new("escape", CancelCompose, None),
            ]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            let bounds = Bounds::centered(None, size(px(1120.), px(740.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.), px(460.))),
                window_background: WindowBackgroundAppearance::Blurred,
                titlebar: Some(TitlebarOptions {
                    title: Some(flavor::APP_NAME.into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(18.), px(18.))),
                }),
                ..TitleBar::window_options()
            };

            let (main, _) = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| AppShell::new(window, cx))
            })
            .expect("failed to open the main window");
            cx.on_window_closed(move |cx, _| {
                if !cx.windows().contains(&main) {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
