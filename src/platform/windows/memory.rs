//! Process memory housekeeping after the UI hides.

#![allow(unsafe_code)]

use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

/// Compact free heap space and trim the process working set after the hidden UI has released
/// its window and GPU resources, so the launcher stops holding resident pages while idle.
pub fn trim_after_hide() {
    // SAFETY: both handles are process-owned pseudo/standard handles and the calls are safe to
    // run from a background maintenance thread. Errors are non-fatal.
    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapCompact(heap, 0);
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
