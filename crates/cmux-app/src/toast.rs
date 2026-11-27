//! Windows toast notifications.
//!
//! Shown when an agent asks for attention (OSC 9/99/777, or
//! `cmux-windows notify`). On non-Windows targets this is a no-op.

#[cfg(windows)]
pub fn show(title: &str, body: &str) {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        winrt_notification::Toast::new(winrt_notification::Toast::POWERSHELL_APP_ID)
            .title(title)
            .text1(body)
            .sound(Some(winrt_notification::Sound::Default))
            .show()?;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("cmux-windows: failed to show toast: {e}");
    }
}

#[cfg(not(windows))]
pub fn show(title: &str, body: &str) {
    // No toast support on this platform; log so the event is visible.
    eprintln!("cmux-windows notification: {title} — {body}");
}
