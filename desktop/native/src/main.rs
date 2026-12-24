#![cfg_attr(windows, windows_subsystem = "windows")]

mod media;
mod pages;
mod platform;
mod rich;
mod view;
mod worker;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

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

    platform::register_notifications();
    let app = AppWindow::new()?;
    app.set_version(env!("CHAT_VERSION").into());
    app.set_server(vylaris_common::load_server().unwrap_or_default().into());
    // Ohne passende Systemschrift bricht der Software-Renderer beim Start ab.
    if std::path::Path::new(r"C:\Windows\Fonts\segoeui.ttf").exists() {
        app.set_ui_font("Segoe UI".into());
    }

    let (tx, rx) = channel::<Cmd>();
    let cancel_browser = Arc::new(AtomicBool::new(false));
    worker::spawn(app.as_weak(), cancel_browser.clone(), rx);
    let _ = tx.send(Cmd::Start);

    fn post(tx: &Sender<Cmd>, win: &Weak<AppWindow>, cmd: Cmd) {
        if let Some(w) = win.upgrade().filter(|_| !cmd.quiet()) {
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
    on!(on_vote, |m, o| Cmd::Vote(i64::from(m), i64::from(o)));
    on!(on_attach, | | Cmd::Attach);
    on!(on_older, | | Cmd::Older);
    on!(on_select_message, |id| Cmd::Select(i64::from(id)));
    on!(on_action, |id| Cmd::Action(id.into()));
    on!(on_item, |id| Cmd::Item(id.into()));
    on!(on_cancel_context, | | Cmd::CancelContext);
    on!(on_undo, | | Cmd::Undo);
    on!(on_retry, | | Cmd::Retry);
    on!(on_start_action, |a| Cmd::StartAction(a.into()));
    let w = app.as_weak();
    app.on_dismiss_snack(move || {
        if let Some(a) = w.upgrade() {
            a.set_snack("".into());
        }
    });

    let w = app.as_weak();
    app.on_close_sheet(move || {
        if let Some(a) = w.upgrade() {
            a.set_sheet_open(false);
        }
    });
    on!(on_block_changed, |i, v| Cmd::BlockChanged(i as usize, v.into()));
    on!(on_block_pressed, |i| Cmd::BlockPressed(i as usize));
    on!(on_page_close, | | Cmd::PageBack);
    on!(on_page_quit, | | Cmd::PageQuit);
    on!(on_draft_edited, |t| Cmd::Draft(t.into()));
    on!(on_suggestion, |n| Cmd::Suggestion(n.into()));
    on!(on_record, | | Cmd::Record);
    on!(on_play, |id| Cmd::Play(i64::from(id)));
    on!(on_open_picture, |id| Cmd::OpenPicture(i64::from(id)));
    on!(on_browser_login, |s| Cmd::BrowserLogin(s.into()));
    on!(on_forgot, |s| Cmd::Public(s.into(), "forgot"));
    on!(on_register, |s| Cmd::Public(s.into(), "register"));
    on!(on_privacy, |s| Cmd::Public(s.into(), "privacy"));
    on!(on_notifications, | | Cmd::Notifications);
    on!(on_copy_selection, | | Cmd::Selection("copy"));
    on!(on_forward_selection, | | Cmd::Selection("forward"));
    on!(on_delete_selection, | | Cmd::Selection("delete"));
    on!(on_bookmark_selection, | | Cmd::Selection("bookmark"));
    on!(on_end_selection, | | Cmd::Selection("end"));
    app.on_open_link(|url| pages::open_external(&url));
    app.on_cancel_browser(move || cancel_browser.store(true, Ordering::Relaxed));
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
