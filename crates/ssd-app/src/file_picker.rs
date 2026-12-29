//! SDL's asynchronous system file picker, shared by first launch and the Data packs screen.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::mpsc::{self, Receiver, Sender};

pub enum Choice {
    File(String),
    Cancelled,
    Unavailable,
}

pub const UNAVAILABLE: &str = if cfg!(target_os = "linux") {
    "Could not open the file picker. Try Desktop Mode."
} else {
    "Could not open the file picker."
};

/// Ask for one file. Its name can also be an Android `content://` address.
pub fn open() -> Receiver<Choice> {
    let (sender, receiver) = mpsc::channel();
    let userdata = Box::into_raw(Box::new(sender)).cast::<c_void>();
    // SAFETY: SDL calls picked once, including on cancellation and error. The current SDL
    // window (if focused) is the parent for the desktop portal.
    unsafe {
        #[cfg(target_os = "linux")]
        let parent = sdl3::sys::keyboard::SDL_GetKeyboardFocus();
        #[cfg(not(target_os = "linux"))]
        let parent = std::ptr::null_mut();
        sdl3::sys::dialog::SDL_ShowOpenFileDialog(
            Some(picked),
            userdata,
            parent,
            std::ptr::null(),
            0,
            std::ptr::null(),
            false,
        );
    }
    receiver
}

unsafe extern "C" fn picked(userdata: *mut c_void, files: *const *const c_char, _filter: c_int) {
    // SAFETY: the callback owns the sender even if the screen has already gone away.
    let sender = unsafe { Box::from_raw(userdata.cast::<Sender<Choice>>()) };
    let choice = if files.is_null() {
        log::warn!("file picker: {}", sdl3::get_error());
        Choice::Unavailable
    } else {
        // SAFETY: a non-null list is null-terminated, and SDL keeps its names alive and NUL-terminated for the
        // callback.
        let first = unsafe { *files };
        let name = (!first.is_null()).then(|| unsafe { CStr::from_ptr(first) });
        chosen(name)
    };
    let _ = sender.send(choice);
}

/// What the first name of SDL's list says. An empty list means Cancel, and so does an empty name: SDL's zenity
/// fallback passes one.
fn chosen(name: Option<&CStr>) -> Choice {
    match name {
        Some(name) if !name.is_empty() => Choice::File(name.to_string_lossy().into_owned()),
        _ => Choice::Cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_name_and_an_empty_name_are_a_cancel() {
        assert!(matches!(chosen(None), Choice::Cancelled));
        assert!(matches!(chosen(Some(c"")), Choice::Cancelled));
        assert!(matches!(chosen(Some(c"/a/rom.sfc")), Choice::File(name) if name == "/a/rom.sfc"));
    }
}
