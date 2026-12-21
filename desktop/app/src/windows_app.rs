use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use vylaris_common as common;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, SetForegroundWindow, ShowWindow, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, SW_RESTORE};
use wry::http::{Request, Response};
use wry::{WebContext, WebViewBuilder};

const SETUP_HTML: &str = include_str!("setup.html");
const SETUP_URL: &str = "http://vylaris.setup/";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn message(text: &str, flags: u32) {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(common::APP_NAME).as_ptr(), MB_OK | flags) };
}

enum UserEvent {
    Connect(String),
}

pub fn run() {
    let change_server = std::env::args().any(|a| a == "--server");

    // Nur eine Instanz: sonst das vorhandene Fenster nach vorne holen.
    unsafe {
        CreateMutexW(std::ptr::null(), 0, wide(common::MUTEX_NAME).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if change_server {
                message("Bitte zuerst VylarisChat schliessen und dann die Serveradresse ändern.", MB_ICONINFORMATION);
                return;
            }
            let win = FindWindowW(std::ptr::null(), wide(common::APP_NAME).as_ptr());
            if !win.is_null() {
                ShowWindow(win, SW_RESTORE);
                SetForegroundWindow(win);
            }
            return;
        }
    }

    if wry::webview_version().is_err() {
        message("Die Microsoft-Edge-WebView2-Laufzeit fehlt.\n\nBitte von https://developer.microsoft.com/microsoft-edge/webview2/ installieren und VylarisChat neu starten.", MB_ICONERROR);
        return;
    }

    let server = if change_server { None } else { common::load_server() };
    let in_setup = Arc::new(AtomicBool::new(server.is_none()));
    let current = Arc::new(std::sync::Mutex::new(server.clone().unwrap_or_default()));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title(common::APP_NAME)
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(420.0, 560.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => return message(&format!("Fenster konnte nicht geöffnet werden: {e}"), MB_ICONERROR),
    };

    let mut context = WebContext::new(Some(common::data_dir().join("WebView2")));
    let start = server.unwrap_or_else(|| SETUP_URL.to_string());

    let proxy = event_loop.create_proxy();
    let ipc_setup = in_setup.clone();
    let nav_setup = in_setup.clone();
    let nav_server = current.clone();

    let webview = WebViewBuilder::with_web_context(&mut context)
        .with_url(&start)
        .with_custom_protocol("vylaris".into(), |_id, _req| {
            Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(Cow::Borrowed(SETUP_HTML.as_bytes()))
                .expect("Antwort")
        })
        .with_ipc_handler(move |req: Request<String>| {
            // Nur die eigene Einrichtungsseite darf Befehle senden, nie die Serverseite.
            if ipc_setup.load(Ordering::SeqCst) && req.uri().to_string().starts_with(SETUP_URL) {
                let _ = proxy.send_event(UserEvent::Connect(req.body().clone()));
            }
        })
        .with_navigation_handler(move |url| {
            if url.starts_with("about:") || url.starts_with("blob:") {
                return true;
            }
            if nav_setup.load(Ordering::SeqCst) {
                return url.starts_with(SETUP_URL);
            }
            if common::same_origin(&nav_server.lock().unwrap(), &url) {
                return true;
            }
            if common::may_open_externally(&url) {
                let _ = open::that_detached(&url);
            }
            false
        })
        .with_new_window_req_handler(move |url| {
            // Neue Fenster (Links aus Nachrichten, Datenschutzseite) öffnen im Standardbrowser.
            if common::may_open_externally(&url) {
                let _ = open::that_detached(&url);
            }
            false
        })
        .build(&window);

    let webview = match webview {
        Ok(w) => w,
        Err(e) => return message(&format!("Die Ansicht konnte nicht gestartet werden: {e}"), MB_ICONERROR),
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Connect(input)) => match common::normalize_server(&input) {
                Ok(url) => match common::save_server(&url) {
                    Ok(()) => {
                        *current.lock().unwrap() = url.clone();
                        in_setup.store(false, Ordering::SeqCst);
                        let _ = webview.load_url(&url);
                    }
                    Err(_) => {
                        let _ = webview.evaluate_script("showError('Die Einstellung konnte nicht gespeichert werden.')");
                    }
                },
                // Die Meldungen sind feste Texte ohne Anführungszeichen.
                Err(msg) => {
                    let _ = webview.evaluate_script(&format!("showError('{msg}')"));
                }
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
