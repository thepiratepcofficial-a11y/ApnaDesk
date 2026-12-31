//! ApnaDesk: names the standard Windows pointers.
//!
//! The arrow, the text bar, the hand and so on are the same on every PC. Sending
//! them as pictures and shrinking those to the size of the view turned the text
//! pointer into a blurred vertical line. So the other side gets a fixed number
//! and shows its own Windows pointer. Pointers that a program drew itself are
//! still sent as pictures. The numbers are also in custom_cursor.dart.

use winapi::um::winuser::*;

/// 1.. for a standard pointer. Real picture names are 64-bit hashes.
pub fn standard(handle: u64) -> Option<u64> {
    [
        IDC_ARROW,
        IDC_IBEAM,
        IDC_HAND,
        IDC_WAIT,
        IDC_APPSTARTING,
        IDC_CROSS,
        IDC_SIZEWE,
        IDC_SIZENS,
        IDC_SIZENWSE,
        IDC_SIZENESW,
        IDC_SIZEALL,
        IDC_NO,
        IDC_HELP,
    ]
    .into_iter()
    // Shared by all programs, so the same handle means the same pointer.
    .position(|name| unsafe { LoadCursorW(std::ptr::null_mut(), name) } as u64 == handle)
    .map(|n| n as u64 + 1)
}
