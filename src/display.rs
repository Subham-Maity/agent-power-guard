//! The screen: is it really on, when does the system turn it off, and turning it off now.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

const OFF: u8 = 0;
#[cfg(windows)]
const ON: u8 = 1;
const UNKNOWN: u8 = 255;

/// Follows the real screen state as the system reports it.
pub struct DisplayTracker {
    state: AtomicU8,
}

impl DisplayTracker {
    /// `None` where the system does not report it.
    pub fn is_off(&self) -> Option<bool> {
        match self.state.load(Ordering::Relaxed) {
            UNKNOWN => None,
            s => Some(s == OFF),
        }
    }

    #[cfg(not(windows))]
    pub fn start() -> Arc<Self> {
        Arc::new(Self {
            state: AtomicU8::new(UNKNOWN),
        })
    }

    #[cfg(windows)]
    pub fn start() -> Arc<Self> {
        use windows_sys::core::GUID;
        use windows_sys::Win32::System::Power::{
            PowerSettingRegisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
            POWERBROADCAST_SETTING,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

        // GUID_CONSOLE_DISPLAY_STATE: 0 = off, 1 = on, 2 = dimmed
        const CONSOLE_DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
        const PBT_POWERSETTINGCHANGE: u32 = 0x8013;

        unsafe extern "system" fn changed(
            context: *const core::ffi::c_void,
            event: u32,
            setting: *const core::ffi::c_void,
        ) -> u32 {
            if event == PBT_POWERSETTINGCHANGE && !context.is_null() && !setting.is_null() {
                let tracker = &*(context as *const DisplayTracker);
                let setting = &*(setting as *const POWERBROADCAST_SETTING);
                if setting.DataLength >= 1 {
                    let v = if setting.Data[0] == 0 { OFF } else { ON };
                    tracker.state.store(v, Ordering::Relaxed);
                }
            }
            0
        }

        let tracker = Arc::new(Self {
            state: AtomicU8::new(UNKNOWN),
        });
        // The callback can arrive at any time until the program ends, so one reference is kept
        // forever on purpose.
        let context = Arc::into_raw(Arc::clone(&tracker));
        let params = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(changed),
            Context: context as *mut core::ffi::c_void,
        };
        let mut handle: *mut core::ffi::c_void = std::ptr::null_mut();
        let failed = unsafe {
            PowerSettingRegisterNotification(
                &CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                &params as *const _ as _,
                &mut handle,
            )
        } != 0;
        if failed {
            unsafe { drop(Arc::from_raw(context)) };
        }
        tracker
    }
}

/// The system's own "turn the screen off after" times in seconds: plugged in, on battery.
/// Zero means never.
#[cfg(windows)]
mod timeouts {
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::System::Power::{
        PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme,
        PowerWriteACValueIndex, PowerWriteDCValueIndex,
    };

    const VIDEO: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
    const VIDEO_IDLE: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);

    fn with_scheme<T>(f: impl FnOnce(*const GUID) -> Option<T>) -> Option<T> {
        unsafe {
            let mut scheme: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(std::ptr::null_mut(), &mut scheme) != 0 || scheme.is_null() {
                return None;
            }
            let out = f(scheme);
            LocalFree(scheme as _);
            out
        }
    }

    pub fn read() -> Option<(u32, u32)> {
        with_scheme(|scheme| unsafe {
            let (mut ac, mut dc) = (0u32, 0u32);
            let none = std::ptr::null_mut();
            let ok = PowerReadACValueIndex(none, scheme, &VIDEO, &VIDEO_IDLE, &mut ac) == 0
                && PowerReadDCValueIndex(none, scheme, &VIDEO, &VIDEO_IDLE, &mut dc) == 0;
            ok.then_some((ac, dc))
        })
    }

    pub fn write(ac: u32, dc: u32) -> bool {
        with_scheme(|scheme| unsafe {
            let none = std::ptr::null_mut();
            let ok = PowerWriteACValueIndex(none, scheme, &VIDEO, &VIDEO_IDLE, ac) == 0
                && PowerWriteDCValueIndex(none, scheme, &VIDEO, &VIDEO_IDLE, dc) == 0
                && PowerSetActiveScheme(none, scheme) == 0;
            ok.then_some(())
        })
        .is_some()
    }
}

#[cfg(windows)]
pub use timeouts::{read as read_timeouts, write as write_timeouts};

#[cfg(not(windows))]
pub fn read_timeouts() -> Option<(u32, u32)> {
    None
}

#[cfg(not(windows))]
pub fn write_timeouts(_ac: u32, _dc: u32) -> bool {
    false
}

pub fn turn_off_now() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG, WM_SYSCOMMAND,
        };
        let mut res: usize = 0;
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SYSCOMMAND,
            SC_MONITORPOWER as usize,
            2,
            SMTO_ABORTIFHUNG,
            1000,
            &mut res,
        );
    }

    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xset")
            .args(["dpms", "force", "off"])
            .status();
    }

    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("pmset")
            .args(["displaysleepnow"])
            .status();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_reports_the_screen_state() {
        let tracker = DisplayTracker::start();
        // Windows sends the current state right after registering.
        for _ in 0..20 {
            if tracker.is_off().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Build servers have no console display, so this is only checked where there is one.
        assert!(
            std::env::var_os("CI").is_some(),
            "no display state received"
        );
    }

    #[test]
    fn timeouts_can_be_read() {
        assert!(read_timeouts().is_some());
    }
}
