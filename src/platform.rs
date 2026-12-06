//! Thin WASM ↔ JavaScript bridge (see `web/snow_siege.js`) with native fallbacks.
//! localStorage, fullscreen, page visibility, touch detection, gamepads, haptics,
//! viewport size.

#[cfg(target_arch = "wasm32")]
mod imp {
    extern "C" {
        fn ss_storage_set(kp: *const u8, kl: u32, vp: *const u8, vl: u32);
        fn ss_storage_get(kp: *const u8, kl: u32, buf: *mut u8, cap: u32) -> i32;
        fn ss_toggle_fullscreen();
        fn ss_is_fullscreen() -> i32;
        fn ss_page_visible() -> i32;
        fn ss_is_touch() -> i32;
        fn ss_gamepad_count() -> u32;
        fn ss_gamepad_buttons(pad: u32) -> u32;
        fn ss_gamepad_axis(pad: u32, i: u32) -> f32;
        fn ss_css_min_side() -> f32;
        fn ss_loading_done();
        fn ss_context_lost() -> i32;
        fn ss_vibrate(ms: u32);
        fn ss_now_ms() -> f64;
    }

    #[no_mangle]
    pub extern "C" fn snow_siege_crate_version() -> u32 {
        1
    }

    pub fn storage_set(key: &str, value: &str) {
        unsafe {
            ss_storage_set(
                key.as_ptr(),
                key.len() as u32,
                value.as_ptr(),
                value.len() as u32,
            )
        }
    }
    pub fn storage_get(key: &str) -> Option<String> {
        let mut buf = vec![0u8; 16 * 1024];
        let n = unsafe {
            ss_storage_get(
                key.as_ptr(),
                key.len() as u32,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        if n < 0 {
            return None;
        }
        buf.truncate(n as usize);
        String::from_utf8(buf).ok()
    }
    pub fn toggle_fullscreen() {
        unsafe { ss_toggle_fullscreen() }
    }
    pub fn is_fullscreen() -> bool {
        unsafe { ss_is_fullscreen() != 0 }
    }
    pub fn page_visible() -> bool {
        unsafe { ss_page_visible() != 0 }
    }
    pub fn is_touch_device() -> bool {
        unsafe { ss_is_touch() != 0 }
    }
    pub fn gamepad_count() -> u32 {
        unsafe { ss_gamepad_count() }
    }
    pub fn gamepad(pad: u32) -> (u32, [f32; 2]) {
        unsafe {
            (
                ss_gamepad_buttons(pad),
                [ss_gamepad_axis(pad, 0), ss_gamepad_axis(pad, 1)],
            )
        }
    }
    /// Shorter side of the browser viewport in CSS pixels (phone detection).
    pub fn css_min_side() -> f32 {
        unsafe { ss_css_min_side() }
    }
    pub fn loading_done() {
        unsafe { ss_loading_done() }
    }
    pub fn context_lost() -> bool {
        unsafe { ss_context_lost() != 0 }
    }
    pub fn vibrate(ms: u32) {
        unsafe { ss_vibrate(ms) }
    }
    pub fn now_ms() -> f64 {
        unsafe { ss_now_ms() }
    }
    pub const IS_WEB: bool = true;
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    static FULLSCREEN: AtomicBool = AtomicBool::new(false);

    fn dir() -> PathBuf {
        let mut p = std::env::var("SNOW_SIEGE_SAVE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("savedata"));
        if p.as_os_str().is_empty() {
            p = PathBuf::from("savedata");
        }
        p
    }
    fn sanitize(key: &str) -> String {
        key.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }
    pub fn storage_set(key: &str, value: &str) {
        let d = dir();
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(format!("{}.json", sanitize(key))), value);
    }
    pub fn storage_get(key: &str) -> Option<String> {
        std::fs::read_to_string(dir().join(format!("{}.json", sanitize(key)))).ok()
    }
    pub fn toggle_fullscreen() {
        let v = !FULLSCREEN.load(Ordering::Relaxed);
        FULLSCREEN.store(v, Ordering::Relaxed);
        macroquad::window::set_fullscreen(v);
    }
    pub fn is_fullscreen() -> bool {
        FULLSCREEN.load(Ordering::Relaxed)
    }
    pub fn page_visible() -> bool {
        true
    }
    pub fn is_touch_device() -> bool {
        std::env::var("SNOW_SIEGE_TOUCH").is_ok()
    }
    pub fn gamepad_count() -> u32 {
        0
    }
    pub fn gamepad(_pad: u32) -> (u32, [f32; 2]) {
        (0, [0.0, 0.0])
    }
    /// Native windows: allow simulating a phone with SNOW_SIEGE_PHONE=1.
    pub fn css_min_side() -> f32 {
        if std::env::var("SNOW_SIEGE_PHONE").is_ok() {
            380.0
        } else {
            macroquad::window::screen_width().min(macroquad::window::screen_height())
        }
    }
    pub fn loading_done() {}
    pub fn context_lost() -> bool {
        false
    }
    pub fn vibrate(_ms: u32) {}
    pub fn now_ms() -> f64 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    pub const IS_WEB: bool = false;
}

pub use imp::*;

/// Standard-mapping gamepad button bits (as packed by snow_siege.js).
pub mod pad {
    pub const A: u32 = 1 << 0;
    pub const B: u32 = 1 << 1;
    pub const X: u32 = 1 << 2;
    pub const Y: u32 = 1 << 3;
    pub const LB: u32 = 1 << 4;
    pub const RB: u32 = 1 << 5;
    pub const LT: u32 = 1 << 6;
    pub const RT: u32 = 1 << 7;
    pub const SELECT: u32 = 1 << 8;
    pub const START: u32 = 1 << 9;
    pub const UP: u32 = 1 << 12;
    pub const DOWN: u32 = 1 << 13;
    pub const LEFT: u32 = 1 << 14;
    pub const RIGHT: u32 = 1 << 15;
}
