use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

type Id = *mut c_void;
type Sel = *const c_void;
type Class = *mut c_void;
type Method = *mut c_void;
type Imp = unsafe extern "C" fn(Id, Sel) -> bool;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn class_getInstanceMethod(class: Class, selector: Sel) -> Method;
    fn method_getImplementation(method: Method) -> Option<Imp>;
    fn method_getTypeEncoding(method: Method) -> *const c_char;
    fn class_addMethod(class: Class, selector: Sel, imp: Imp, types: *const c_char) -> bool;
    fn object_getClass(object: Id) -> Class;
    fn class_getSuperclass(class: Class) -> Class;
    fn class_getName(class: Class) -> *const c_char;
}

const POPUP_PANEL: &CStr = c"NshPopupPanel";

static INHERITED: OnceLock<Imp> = OnceLock::new();

fn is_popup_panel(object: Id) -> bool {
    let mut class = unsafe { object_getClass(object) };
    while !class.is_null() {
        if unsafe { CStr::from_ptr(class_getName(class)) } == POPUP_PANEL {
            return true;
        }
        class = unsafe { class_getSuperclass(class) };
    }
    false
}

unsafe extern "C" fn shares_parent_key_state(this: Id, selector: Sel) -> bool {
    if is_popup_panel(this) {
        return true;
    }
    INHERITED
        .get()
        .is_some_and(|inherited| unsafe { inherited(this, selector) })
}

pub fn install() {
    let panel = unsafe { objc_getClass(c"NSPanel".as_ptr()) };
    let window = unsafe { objc_getClass(c"NSWindow".as_ptr()) };
    if panel.is_null() || window.is_null() {
        eprintln!("popup key state: AppKit window classes missing");
        return;
    }
    let selector = unsafe { sel_registerName(c"_sharesParentKeyState".as_ptr()) };
    let method = unsafe { class_getInstanceMethod(window, selector) };
    let inherited = if method.is_null() {
        None
    } else {
        unsafe { method_getImplementation(method) }
    };
    let Some(inherited) = inherited else {
        eprintln!("popup key state: NSWindow has no _sharesParentKeyState");
        return;
    };
    if INHERITED.set(inherited).is_err() {
        return;
    }
    let types = unsafe { method_getTypeEncoding(method) };
    if !unsafe { class_addMethod(panel, selector, shares_parent_key_state, types) } {
        eprintln!("popup key state: NSPanel already defines _sharesParentKeyState");
    }
}
