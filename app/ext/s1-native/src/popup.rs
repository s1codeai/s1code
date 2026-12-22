pub use ffi::s1_keep_popup_focus as keep_focus;

#[swift_bridge::bridge]
mod ffi {
    extern "Swift" {
        fn s1_keep_popup_focus();
    }
}
