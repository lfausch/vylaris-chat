#![cfg_attr(windows, windows_subsystem = "windows")]

mod platform;
mod view;
mod worker;

use std::sync::mpsc::{channel, Sender};

use slint::{ComponentHandle, ModelRc, Weak};
use worker::Cmd;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if platform::handle_install_args(&args) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--restarted") {
        // Der vorherige Prozess muss zuerst beendet sein.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    if !platform::single_instance() {
        return Ok(());
    }

    let app = AppWindow::new()?;
    app.set_version(env!("CHAT_VERSION").into());
    app.set_server(vylaris_common::load_server().unwrap_or_default().into());
    // Ohne passende Systemschrift bricht der Software-Renderer beim Start ab.
    if std::path::Path::new(r"C:\Windows\Fonts\segoeui.ttf").exists() {
        app.set_ui_font("Segoe UI".into());
    }

    let (tx, rx) = channel::<Cmd>();
    worker::spawn(app.as_weak(), tx.clone(), rx);
    let _ = tx.send(Cmd::Start);

    fn post(tx: &Sender<Cmd>, win: &Weak<AppWindow>, cmd: Cmd) {
        if let Some(w) = win.upgrade() {
            w.set_busy(true);
            w.set_error("".into());
        }
        let _ = tx.send(cmd);
    }
    macro_rules! on {
        ($method:ident, |$($arg:ident),*| $cmd:expr) => {{
            let (t, w) = (tx.clone(), app.as_weak());
            app.$method(move |$($arg),*| post(&t, &w, $cmd));
        }};
    }
    on!(on_login, |s, e, p| Cmd::Login(s.into(), e.into(), p.into()));
    on!(on_two_factor, |c| Cmd::TwoFactor(c.into()));
    on!(on_unlock, |p| Cmd::Unlock(p.into()));
    on!(on_skip_unlock, | | Cmd::SkipUnlock);
    on!(on_send, |text| Cmd::Send(text.into()));
    on!(on_logout, | | Cmd::Logout);
    on!(on_menu, | | Cmd::Menu);
    on!(on_chat_menu, | | Cmd::ChatMenu);
    on!(on_attach, | | Cmd::Attach);
    on!(on_older, | | Cmd::Older);
    on!(on_select_message, |id| Cmd::Select(i64::from(id)));
    on!(on_action, |id| Cmd::Action(id.into()));
    on!(on_item, |id| Cmd::Item(id.into()));
    on!(on_cancel_context, | | Cmd::CancelContext);

    let (t, w) = (tx.clone(), app.as_weak());
    app.on_submit(move || {
        if let Some(a) = w.upgrade() {
            let fields = [a.get_field1().into(), a.get_field2().into(), a.get_field3().into()];
            post(&t, &w, Cmd::Submit(fields));
        }
    });
    let w = app.as_weak();
    app.on_close_sheet(move || {
        if let Some(a) = w.upgrade() {
            a.set_sheet_open(false);
            view::clear_fields(&a);
        }
    });
    let w = app.as_weak();
    app.on_open_unlock(move || {
        if let Some(a) = w.upgrade() {
            a.set_screen("unlock".into());
        }
    });
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_open_conversation(move |id, name| {
        if let Some(a) = w.upgrade() {
            a.set_current(id);
            a.set_current_name(name);
            a.set_messages(ModelRc::default());
            a.set_draft("".into());
            a.set_context("".into());
            a.set_selected(0);
        }
        post(&t, &w, Cmd::Open(i64::from(id)));
    });
    app.on_restart(|| {
        platform::restart();
        let _ = slint::quit_event_loop();
    });

    app.run()
}
