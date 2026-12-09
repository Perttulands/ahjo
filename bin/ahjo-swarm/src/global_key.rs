//! Swarm's one global key (ADR 0008): Ctrl+Shift+F12 opens a report
//! whichever program has the keyboard. Windows hands the key to a thread
//! of its own here, which holds it for as long as the app runs and gives
//! it back when the app ends. A key another program already holds is said
//! on the status line; inside Swarm's window the same key still works as
//! the report's chord.

use ahjo_app_kit::frame::Status;
use ahjo_app_kit::host::Host;
use ahjo_app_shell::Shell;
use gpui::{App, WindowHandle};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_F12,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

/// Takes the key and, each time it is pressed, runs the report's chord in
/// `shell`'s window.
pub fn listen(shell: WindowHandle<Shell>, cx: &mut App) {
    let (press, presses) = async_channel::unbounded::<()>();
    let (hold, held) = async_channel::bounded::<Result<(), String>>(1);
    let thread = std::thread::Builder::new()
        .name("global-key".into())
        .spawn(move || {
            // SAFETY: plain Win32 calls. The key is registered to this
            // thread, whose message queue is read here until the app ends.
            unsafe {
                let got = RegisterHotKey(
                    None,
                    1,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    u32::from(VK_F12.0),
                )
                .map_err(|e| e.message());
                let taken = got.is_ok();
                let _ = hold.send_blocking(got);
                if !taken {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY && press.send_blocking(()).is_err() {
                        return;
                    }
                }
            }
        });
    if let Err(e) = thread {
        log::error!("the global key did not start: {e}");
        return;
    }
    cx.spawn(async move |cx| {
        if let Ok(Err(why)) = held.recv().await {
            log::warn!("Ctrl+Shift+F12 was not taken: {why}");
            let _ = shell.update(cx, |shell, _, cx| {
                Host::new(shell.hub()).report(
                    Status::failure(
                        "Ctrl+Shift+F12 is held by another program, so it opens a report only inside Swarm",
                    ),
                    cx,
                );
            });
            return;
        }
        while presses.recv().await.is_ok() {
            let _ = shell.update(cx, |shell, window, cx| {
                shell.run_chord(ahjo_issue_app::REPORT, window, cx);
            });
        }
    })
    .detach();
}
