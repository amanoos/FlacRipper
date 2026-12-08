//! FlacRipper, the desktop window. A thin host: it shows the page from `assets`, passes the
//! page's requests to `app_core::ipc` and sends the replies back. It has no ripping, status or
//! network logic of its own.
//!
//! `flacripper --smoke` opens the window, waits for the page to load and list the drives, prints
//! what the page shows and exits; it is how the host is checked end to end without a person.

// A release build is a window, not a console program.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod icon;
mod icon_pixels;
mod startup;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use app_core::ipc::{handle_with, DriveBackend, Emit};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;
use wry::http::{header, Response, StatusCode};
use wry::WebViewBuilder;

enum UserEvent {
    /// A reply for the page, as JSON text.
    Reply(String),
    /// Smoke mode: look at what the page shows now.
    Probe,
    /// Smoke mode: what the page showed.
    Probed(String),
    /// Rip smoke mode: press Start in the page (cover off, so nothing goes to the network).
    PressStart,
    /// Rip smoke mode: look at the progress and the result.
    RipProbe,
    /// Rip smoke mode: what the page showed.
    RipProbed(String),
    /// Files were dropped on the window.
    Dropped(Vec<std::path::PathBuf>),
}

fn respond(path: &str) -> Response<Cow<'static, [u8]>> {
    match assets::route(path) {
        Some((content_type, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::CONTENT_SECURITY_POLICY, assets::CSP)
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Borrowed(bytes))
            .expect("a fixed response is valid"),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Cow::Borrowed(&b"not found"[..]))
            .expect("a fixed response is valid"),
    }
}

/// What a smoke run reports: on the console, and in the file named by `FLACRIPPER_SMOKE_OUT`
/// (a release build has no console).
fn say(text: &str) {
    println!("{text}");
    if let Some(path) = std::env::var_os("FLACRIPPER_SMOKE_OUT") {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{text}");
        }
    }
}

fn main() {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let smoke_rip = std::env::args().any(|a| a == "--smoke-rip");
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(format!("FlacRipper {}", env!("CARGO_PKG_VERSION")))
        .with_inner_size(LogicalSize::new(900.0, 720.0))
        .with_window_icon(icon::window_icon())
        .with_taskbar_icon(icon::window_icon())
        .build(&event_loop)
        .unwrap_or_else(|e| startup::fail("The window", &e.to_string(), false));

    let ipc_proxy = proxy.clone();
    let drop_proxy = proxy.clone();
    let backend = Arc::new(DriveBackend::standard());
    let drops = backend.clone();
    // The web view keeps its cache and profile beside the program, not in the user's profile.
    let mut web_context = wry::WebContext::new(Some(app_core::portable::web_view_data_in(
        &app_core::portable::app_dir(),
    )));
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_custom_protocol("app".to_string(), |_id, request| {
            respond(request.uri().path())
        })
        .with_url(assets::START_URL)
        .with_navigation_handler(|url| assets::navigation_allowed(&url))
        .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Deny)
        // The host takes dropped files, so the web view never opens one and the page never
        // sees a path.
        .with_drag_drop_handler(move |event| {
            if let wry::DragDropEvent::Drop { paths, .. } = event {
                let _ = drop_proxy.send_event(UserEvent::Dropped(paths));
            }
            true
        })
        .with_ipc_handler(move |request| {
            let body = request.into_body();
            let proxy = ipc_proxy.clone();
            let backend = backend.clone();
            // Drive access can take seconds; never on the window's thread.
            std::thread::spawn(move || {
                // A running rip pushes its events through the same channel as replies.
                let events = proxy.clone();
                let emit: Emit = Arc::new(move |text| {
                    let _ = events.send_event(UserEvent::Reply(text));
                });
                let reply = handle_with(backend.as_ref(), &body, &emit);
                let _ = proxy.send_event(UserEvent::Reply(reply));
            });
        })
        .build(&window)
        .unwrap_or_else(|e| startup::fail("The web view", &e.to_string(), true));

    if smoke {
        let probe = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let _ = probe.send_event(UserEvent::Probe);
        });
    }
    if smoke_rip {
        // Wait for the page to read the disc, press Start, then look every 20 s until the result
        // is on screen. Used for the hardware check of the whole path through the window.
        let driver = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let _ = driver.send_event(UserEvent::PressStart);
            loop {
                std::thread::sleep(Duration::from_secs(20));
                if driver.send_event(UserEvent::RipProbe).is_err() {
                    break;
                }
            }
        });
    }

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Reply(text)) => {
                // The reply goes in as a JSON string literal, so nothing in it is ever code.
                let literal = serde_json::to_string(&text).expect("a string is JSON");
                let _ = webview.evaluate_script(&format!("window.__bridge_receive({literal})"));
            }
            Event::UserEvent(UserEvent::Dropped(paths)) => {
                // The engine keeps the paths; the page is only told that something arrived.
                drops.files_dropped(paths);
                let literal = serde_json::to_string(&app_core::ipc::dropped_json())
                    .expect("a string is JSON");
                let _ = webview.evaluate_script(&format!("window.__bridge_receive({literal})"));
            }
            Event::UserEvent(UserEvent::Probe) => {
                let done = proxy.clone();
                let _ = webview.evaluate_script_with_callback(
                    "JSON.stringify({title: document.title, \
                      drives: document.querySelectorAll('#drives button').length, \
                      rows: document.querySelectorAll('#disc tbody tr').length, \
                      names: document.querySelectorAll('#names button').length, \
                      settings: document.querySelectorAll('#settings input').length, \
                      status: document.getElementById('status').textContent})",
                    move |result| {
                        let _ = done.send_event(UserEvent::Probed(result));
                    },
                );
            }
            Event::UserEvent(UserEvent::Probed(result)) => {
                say(&result);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::PressStart) => {
                let _ = webview.evaluate_script(
                    "document.getElementById('opt-cover').checked = false; \
                     document.querySelector('#rip form').requestSubmit(); \
                     setTimeout(() => { \
                       const go = [...document.querySelectorAll('#progress button')] \
                         .find(b => b.textContent.startsWith('Start')); \
                       if (go) go.click(); \
                     }, 1500);",
                );
            }
            Event::UserEvent(UserEvent::RipProbe) => {
                let done = proxy.clone();
                let _ = webview.evaluate_script_with_callback(
                    "JSON.stringify({done: document.getElementById('result').children.length > 0, \
                      estimate: document.getElementById('estimate').textContent, \
                      progress: document.getElementById('progress').innerText, \
                      result: document.getElementById('result').innerText, \
                      status: document.getElementById('status').textContent})",
                    move |result| {
                        let _ = done.send_event(UserEvent::RipProbed(result));
                    },
                );
            }
            Event::UserEvent(UserEvent::RipProbed(result)) => {
                say(&result);
                if result.contains("\"done\":true") {
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
