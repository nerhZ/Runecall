//! Monitor brightness control using the high-level monitor configuration API (dxva2).
//!
//! `GetMonitorBrightness` / `SetMonitorBrightness` work on displays that expose internal
//! software brightness control (typically laptop panels). External and virtual displays
//! usually do not support this API and report a clear unsupported error instead.

#![allow(unsafe_code)]

use windows_sys::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::brightness::{BrightnessInfo, percent_from_raw, raw_for_percent};

const UNSUPPORTED: &str = "Brightness control is not supported on this display.";
const NO_DISPLAY: &str = "No active display was found.";
const SET_FAILED: &str = "Could not change brightness on this display.";

/// Owns the physical monitor handles returned by `GetPhysicalMonitorsFromHMONITOR` and always
/// releases them on drop.
struct PhysicalMonitors {
    monitors: Vec<PHYSICAL_MONITOR>,
}

impl Drop for PhysicalMonitors {
    fn drop(&mut self) {
        if self.monitors.is_empty() {
            return;
        }
        // SAFETY: `monitors` is the array filled by GetPhysicalMonitorsFromHMONITOR and has not
        // been destroyed yet.
        unsafe {
            DestroyPhysicalMonitors(self.monitors.len() as u32, self.monitors.as_ptr());
        }
    }
}

/// The pointer monitor matches where Rune places the overlay (UnderPointer).
fn target_monitor() -> HMONITOR {
    // SAFETY: stack outputs are initialized and the monitor queries are read-only.
    unsafe {
        let mut point = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut point) != 0 {
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            if !monitor.is_null() {
                return monitor;
            }
        }
        MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)
    }
}

fn physical_monitors(monitor: HMONITOR) -> Result<PhysicalMonitors, String> {
    // SAFETY: `count` is a valid output pointer for the read-only monitor query.
    let mut count = 0u32;
    let ok = unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) };
    if ok == 0 || count == 0 {
        return Err(UNSUPPORTED.to_owned());
    }
    // Defensive cap: physical monitor arrays are tiny in practice.
    let count = count.min(32);
    let mut monitors: Vec<PHYSICAL_MONITOR> =
        (0..count).map(|_| PHYSICAL_MONITOR::default()).collect();
    // SAFETY: `monitors` has room for `count` entries and remains alive in the returned guard.
    let ok = unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, count, monitors.as_mut_ptr()) };
    if ok == 0 {
        return Err(UNSUPPORTED.to_owned());
    }
    Ok(PhysicalMonitors { monitors })
}

fn read_from(monitors: &PhysicalMonitors) -> Result<BrightnessInfo, String> {
    for physical in &monitors.monitors {
        let (mut min, mut current, mut max) = (0u32, 0u32, 0u32);
        // SAFETY: `physical.hPhysicalMonitor` is owned by `monitors`; all outputs are stack vars.
        let ok = unsafe {
            GetMonitorBrightness(physical.hPhysicalMonitor, &mut min, &mut current, &mut max)
        };
        if ok != 0 && max > min {
            return Ok(BrightnessInfo {
                percent: percent_from_raw(current, min, max),
                min,
                max,
            });
        }
    }
    Err(UNSUPPORTED.to_owned())
}

/// Read the brightness of the display under the pointer.
pub fn read() -> Result<BrightnessInfo, String> {
    let monitor = target_monitor();
    if monitor.is_null() {
        return Err(NO_DISPLAY.to_owned());
    }
    let monitors = physical_monitors(monitor)?;
    read_from(&monitors)
}

/// Set the brightness of the display under the pointer to `percent` (0 to 100).
pub fn set(percent: u8) -> Result<BrightnessInfo, String> {
    let monitor = target_monitor();
    if monitor.is_null() {
        return Err(NO_DISPLAY.to_owned());
    }
    let monitors = physical_monitors(monitor)?;
    for physical in &monitors.monitors {
        let (mut min, mut current, mut max) = (0u32, 0u32, 0u32);
        // SAFETY: `physical.hPhysicalMonitor` is owned by `monitors`; outputs are stack vars.
        let ok = unsafe {
            GetMonitorBrightness(physical.hPhysicalMonitor, &mut min, &mut current, &mut max)
        };
        if ok == 0 || max <= min {
            continue;
        }
        let raw = raw_for_percent(percent, min, max);
        // SAFETY: `physical.hPhysicalMonitor` is owned by `monitors` and `raw` is within the
        // range reported by GetMonitorBrightness above.
        let result = unsafe { SetMonitorBrightness(physical.hPhysicalMonitor, raw) };
        if result == 0 {
            return Err(SET_FAILED.to_owned());
        }
        // Re-read so rounding and display-specific limits are reflected in the UI.
        let (mut min_after, mut current_after, mut max_after) = (0u32, 0u32, 0u32);
        // SAFETY: same live physical monitor handle; outputs are stack variables.
        let readback = unsafe {
            GetMonitorBrightness(
                physical.hPhysicalMonitor,
                &mut min_after,
                &mut current_after,
                &mut max_after,
            )
        };
        if readback != 0 && max_after > min_after {
            return Ok(BrightnessInfo {
                percent: percent_from_raw(current_after, min_after, max_after),
                min: min_after,
                max: max_after,
            });
        }
        return Ok(BrightnessInfo {
            percent: percent.min(100),
            min,
            max,
        });
    }
    Err(UNSUPPORTED.to_owned())
}
