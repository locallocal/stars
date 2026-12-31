//! Read once when a window opens or regains focus, never during painting.

#[cfg(target_os = "macos")]
pub(super) fn reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(windows)]
pub(super) fn reduced() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = 1_i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the supplied buffer.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled == 0
}

/// Run on the background executor. Desktops without this schema use normal motion.
#[cfg(target_os = "linux")]
pub(super) fn reduced() -> bool {
    std::process::Command::new("/usr/bin/gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"false")
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub(super) fn reduced() -> bool {
    false
}
