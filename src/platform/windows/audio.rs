//! Windows Core Audio device enumeration, default endpoint switching, and master volume.
//!
//! Uses the typed Core Audio COM interfaces from the `windows` crate for enumeration and
//! `IAudioEndpointVolume`, and the isolated undocumented `IPolicyConfig` wrapper in
//! `policy_config.rs` for default-device switching. Every unsafe call has a local SAFETY note.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
    eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToStringAlloc,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::GUID;

use crate::audio::{AudioDevice, AudioFlow, AudioInfo};

const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

fn data_flow(flow: AudioFlow) -> EDataFlow {
    match flow {
        AudioFlow::Output => eRender,
        AudioFlow::Input => eCapture,
    }
}

fn create_enumerator() -> Result<IMMDeviceEnumerator, String> {
    // SAFETY: COM is initialized by the caller's ComGuard; MMDeviceEnumerator is the standard
    // in-process Core Audio class and the returned interface is an owned Rust wrapper.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|err| format!("Could not access Windows audio devices: {err}"))?;
    Ok(enumerator)
}

/// Convert an owned `GetId` string and release the COM task allocation.
fn take_device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: `device` is a live IMMDevice; GetId returns a CoTaskMem-allocated null-terminated
    // string owned by the caller until CoTaskMemFree.
    let raw = unsafe { device.GetId() }.ok()?;
    // SAFETY: `raw` points to a null-terminated UTF-16 string from GetId.
    let text = unsafe { raw.to_string() }.ok();
    // SAFETY: `raw` came from GetId (CoTaskMemAlloc) and has not been freed yet.
    unsafe {
        CoTaskMemFree(Some(raw.0 as *const c_void));
    }
    text
}

/// Read PKEY_Device_FriendlyName, releasing both the PROPVARIANT and task allocation.
fn friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: `device` is live; OpenPropertyStore returns an owned property store wrapper.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    // SAFETY: the property key is a valid static PROPERTYKEY; GetValue returns an owned
    // PROPVARIANT that we clear before returning.
    let mut value: PROPVARIANT = unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) }.ok()?;
    // SAFETY: `value` is a live PROPVARIANT returned by GetValue; PropVariantToStringAlloc
    // returns a CoTaskMem-allocated UTF-16 string for string types.
    let text = unsafe { PropVariantToStringAlloc(&value) }
        .ok()
        .and_then(|raw| {
            // SAFETY: `raw` is a null-terminated UTF-16 string from PropVariantToStringAlloc.
            let text = unsafe { raw.to_string() }.ok();
            // SAFETY: `raw` came from PropVariantToStringAlloc (CoTaskMemAlloc) and is freed once.
            unsafe {
                CoTaskMemFree(Some(raw.0 as *const c_void));
            }
            text
        });
    // SAFETY: clears any internal allocation owned by `value`; called exactly once.
    let _ = unsafe { PropVariantClear(&mut value) };
    text
}

fn list_devices(
    enumerator: &IMMDeviceEnumerator,
    flow: AudioFlow,
) -> Result<Vec<AudioDevice>, String> {
    let flow_code = data_flow(flow);
    // SAFETY: Core Audio is initialized on this thread and the enumerator is live; returned
    // COM interfaces are owned wrappers.
    let collection = unsafe { enumerator.EnumAudioEndpoints(flow_code, DEVICE_STATE_ACTIVE) }
        .map_err(|err| format!("Could not list {} devices: {err}", flow.label()))?;
    // SAFETY: the enumerator is live; a missing default endpoint is reported as an error and
    // translated to `None` so the list still works.
    let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(flow_code, eConsole) }
        .ok()
        .and_then(|device| take_device_id(&device));
    // SAFETY: `collection` is a live IMMDeviceCollection; GetCount has no pointer arguments.
    let count = unsafe { collection.GetCount() }
        .map_err(|err| format!("Could not count {} devices: {err}", flow.label()))?;
    let mut devices = Vec::new();
    for index in 0..count.min(64) {
        // SAFETY: index is below the reported count; Item returns an owned IMMDevice wrapper.
        let Ok(device) = (unsafe { collection.Item(index) }) else {
            continue;
        };
        let Some(id) = take_device_id(&device) else {
            continue;
        };
        let name = friendly_name(&device)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| format!("{} device", flow.title()));
        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(AudioDevice {
            id,
            name,
            is_default,
        });
    }
    devices.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(devices)
}

fn default_output(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice, String> {
    // SAFETY: enumerator is live and COM is initialized; returns an owned endpoint wrapper.
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|err| format!("No default audio output is available: {err}"))
}

fn endpoint_volume(device: &IMMDevice) -> Result<IAudioEndpointVolume, String> {
    // SAFETY: `device` is an active render endpoint; Activate requests the documented
    // IAudioEndpointVolume interface and returns an owned wrapper.
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
        .map_err(|err| format!("Could not access the output volume control: {err}"))
}

/// Read the active output/input devices and the default output's master volume and mute state.
pub fn snapshot() -> Result<AudioInfo, String> {
    let _com = super::shortcut::ComGuard::init_sta();
    let enumerator = create_enumerator()?;
    let outputs = list_devices(&enumerator, AudioFlow::Output)?;
    let inputs = list_devices(&enumerator, AudioFlow::Input)?;
    let (volume, muted) = match default_output(&enumerator) {
        Ok(device) => {
            let endpoint = endpoint_volume(&device)?;
            // SAFETY: endpoint is live; GetMasterVolumeLevelScalar returns a value in 0..=1.
            let scalar = unsafe { endpoint.GetMasterVolumeLevelScalar() }
                .map_err(|err| format!("Could not read output volume: {err}"))?;
            // SAFETY: endpoint is live; GetMute returns a BOOL flag.
            let muted = unsafe { endpoint.GetMute() }
                .map(|flag| flag.as_bool())
                .unwrap_or(false);
            ((scalar.clamp(0.0, 1.0) * 100.0).round() as u8, muted)
        }
        Err(_) => (0, false),
    };
    Ok(AudioInfo {
        outputs,
        inputs,
        volume,
        muted,
    })
}

/// Set the default endpoint for `flow`, then return the refreshed snapshot.
pub fn set_default_device(flow: AudioFlow, id: &str) -> Result<AudioInfo, String> {
    {
        let _com = super::shortcut::ComGuard::init_sta();
        let enumerator = create_enumerator()?;
        let active = list_devices(&enumerator, flow)?;
        if !active.iter().any(|device| device.id == id) {
            return Err(format!(
                "That {} device is no longer available",
                flow.label()
            ));
        }
    }
    super::policy_config::set_default_endpoint(id)?;
    snapshot()
}

/// Set the default output's master volume scalar and return the refreshed snapshot.
pub fn set_volume(percent: u8) -> Result<AudioInfo, String> {
    {
        let _com = super::shortcut::ComGuard::init_sta();
        let enumerator = create_enumerator()?;
        let device = default_output(&enumerator)?;
        let endpoint = endpoint_volume(&device)?;
        let scalar = f32::from(percent.min(100)) / 100.0;
        // SAFETY: endpoint is live, scalar is within 0..=1, and a null event-context GUID is
        // explicitly allowed by IAudioEndpointVolume::SetMasterVolumeLevelScalar.
        unsafe { endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) }
            .map_err(|err| format!("Could not set output volume: {err}"))?;
    }
    snapshot()
}

/// Set the default output's mute state and return the refreshed snapshot.
pub fn set_mute(muted: bool) -> Result<AudioInfo, String> {
    {
        let _com = super::shortcut::ComGuard::init_sta();
        let enumerator = create_enumerator()?;
        let device = default_output(&enumerator)?;
        let endpoint = endpoint_volume(&device)?;
        // SAFETY: endpoint is live and a null event-context GUID is allowed by
        // IAudioEndpointVolume::SetMute.
        unsafe { endpoint.SetMute(muted, std::ptr::null()) }
            .map_err(|err| format!("Could not change output mute: {err}"))?;
    }
    snapshot()
}
