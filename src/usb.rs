//! Unplugs and plugs in USB devices by software, for what hangs after sleep: lights, a mouse,
//! a headset, a camera.
//!
//! Drives, phones and batteries are never touched, because a file could get damaged. The part
//! that runs with administrator rights looks at every device again and does not trust the list
//! it was given.

use std::sync::Mutex;
use std::time::Duration;

/// The hidden command of the part with administrator rights.
pub const COMMAND: &str = "--restart-usb";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Care {
    /// Comes back within a second or two
    Fine,
    /// The internet would drop for a moment
    Network,
    /// Never touched
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub what: &'static str,
    pub care: Care,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Running,
    /// The names of those that came back and of those that did not
    Done(Vec<String>, Vec<String>),
    /// Nothing was changed
    Refused(String),
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);

pub fn stage() -> Stage {
    STAGE.lock().map(|s| s.clone()).unwrap_or_default()
}

fn set_stage(stage: Stage) {
    if let Ok(mut s) = STAGE.lock() {
        *s = stage;
    }
}

pub fn forget_result() {
    if stage() != Stage::Running {
        set_stage(Stage::Idle);
    }
}

pub fn supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// What a device is, from the kinds of its parts. The first match counts.
fn judge(kinds: &[String]) -> (&'static str, Care) {
    const KINDS: [(&str, &str, Care); 20] = [
        ("diskdrive", "Drive", Care::Keep),
        ("cdrom", "Drive", Care::Keep),
        ("volume", "Drive", Care::Keep),
        ("scsiadapter", "Drive", Care::Keep),
        ("usbstor", "Drive", Care::Keep),
        ("uaspstor", "Drive", Care::Keep),
        ("wpd", "Phone or card", Care::Keep),
        ("battery", "Battery backup", Care::Keep),
        // An adapter for Bluetooth also has a small network part
        ("bluetooth", "Bluetooth", Care::Fine),
        ("net", "Network", Care::Network),
        ("camera", "Camera", Care::Fine),
        ("image", "Camera", Care::Fine),
        ("media", "Sound", Care::Fine),
        ("audioendpoint", "Sound", Care::Fine),
        ("printer", "Printer", Care::Fine),
        ("usbprint", "Printer", Care::Fine),
        ("light", "Lights", Care::Fine),
        ("keyboard", "Keyboard", Care::Fine),
        ("mouse", "Mouse", Care::Fine),
        ("hidclass", "Controls or lights", Care::Fine),
    ];
    KINDS
        .iter()
        .find(|(kind, _, _)| kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)))
        .map_or(("Other", Care::Fine), |(_, what, care)| (what, *care))
}

/// The light controllers of motherboards, by maker and product number.
fn is_board_light(id: &str) -> bool {
    const LIGHTS: [&str; 6] = [
        "048d:5702",
        "048d:5711",
        "048d:8297",
        "048d:8950",
        "0b05:19af",
        "0b05:1939",
    ];
    LIGHTS.contains(&id.to_lowercase().as_str())
}

/// Only the signs that names of devices are made of, so that a list cannot carry anything else.
fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 200
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "\\&_-.#:{}".contains(c))
}

/// Restarts the chosen devices in the background. The system asks for permission first.
pub fn start(devices: Vec<Device>) {
    if stage() == Stage::Running {
        return;
    }
    let devices: Vec<Device> = devices
        .into_iter()
        .filter(|d| d.care != Care::Keep && is_plain_id(&d.id))
        .collect();
    if devices.is_empty() {
        return;
    }
    set_stage(Stage::Running);
    std::thread::spawn(move || {
        let before: Vec<Option<u64>> = devices
            .iter()
            .map(|d| system::connected_at(&d.id))
            .collect();
        let ids: Vec<&str> = devices.iter().map(|d| d.id.as_str()).collect();
        if let Err(why) = system::ask_and_run(&ids.join("|")) {
            set_stage(Stage::Refused(why));
            return;
        }
        // They need a moment to report back
        let is_back = |i: usize| system::came_back(&devices[i].id, before[i]);
        for _ in 0..20 {
            if (0..devices.len()).all(is_back) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let (mut back, mut missing) = (Vec::new(), Vec::new());
        for (i, d) in devices.iter().enumerate() {
            let list = if is_back(i) { &mut back } else { &mut missing };
            list.push(d.name.clone());
        }
        set_stage(Stage::Done(back, missing));
    });
}

/// Runs with administrator rights. Answers with the number of devices that failed.
pub fn restart(wanted: &str) -> i32 {
    let present = list();
    let mut failed = 0;
    for id in wanted.split('|').filter(|id| is_plain_id(id)) {
        let ok = present
            .iter()
            .any(|d| d.id.eq_ignore_ascii_case(id) && d.care != Care::Keep)
            && system::replug(id);
        if !ok {
            failed += 1;
        }
        // One after the other, so that never everything is gone at once
        std::thread::sleep(Duration::from_millis(400));
    }
    failed
}

/// Everything that is plugged in, without hubs.
pub fn list() -> Vec<Device> {
    let mut all = system::list();
    all.sort_by(|a, b| {
        let place = |d: &Device| (d.care == Care::Keep, d.care == Care::Network);
        place(a)
            .cmp(&place(b))
            .then_with(|| a.what.cmp(b.what))
            .then_with(|| a.name.cmp(&b.name))
    });
    all
}

/// For the command line. Changes nothing.
pub fn print_list() {
    for d in list() {
        let note = match d.care {
            Care::Fine => "can be restarted",
            Care::Network => "can be restarted, off by default",
            Care::Keep => "is never touched",
        };
        println!("{:<20} {:<44} {}", d.what, d.name, note);
    }
}

#[cfg(windows)]
mod system {
    use super::{is_board_light, judge, Device};
    use std::ffi::c_void;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING};

    #[repr(C)]
    struct Key {
        group: GUID,
        number: u32,
    }

    #[link(name = "cfgmgr32")]
    extern "system" {
        fn CM_Get_Device_ID_List_SizeW(len: *mut u32, filter: *const u16, flags: u32) -> u32;
        fn CM_Get_Device_ID_ListW(filter: *const u16, out: *mut u16, len: u32, flags: u32) -> u32;
        fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, flags: u32) -> u32;
        fn CM_Get_Parent(parent: *mut u32, node: u32, flags: u32) -> u32;
        fn CM_Get_Child(child: *mut u32, node: u32, flags: u32) -> u32;
        fn CM_Get_Sibling(next: *mut u32, node: u32, flags: u32) -> u32;
        fn CM_Get_Device_IDW(node: u32, out: *mut u16, len: u32, flags: u32) -> u32;
        fn CM_Get_DevNode_PropertyW(
            node: u32,
            key: *const Key,
            kind: *mut u32,
            out: *mut u8,
            size: *mut u32,
            flags: u32,
        ) -> u32;
        fn CM_Get_Device_Interface_List_SizeW(
            len: *mut u32,
            group: *const GUID,
            id: *const u16,
            flags: u32,
        ) -> u32;
        fn CM_Get_Device_Interface_ListW(
            group: *const GUID,
            id: *const u16,
            out: *mut u16,
            len: u32,
            flags: u32,
        ) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            device: HANDLE,
            code: u32,
            input: *const c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    const HUB: GUID = GUID::from_u128(0xf18a0e88_c30c_11d0_8815_00a0c906bed8);
    const BASIC: GUID = GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0);
    const REPORTED: GUID = GUID::from_u128(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2);
    const DATES: GUID = GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29);

    const DESCRIPTION: Key = key(BASIC, 2);
    const SERVICE: Key = key(BASIC, 6);
    const CLASS: Key = key(BASIC, 9);
    const FRIENDLY_NAME: Key = key(BASIC, 14);
    const PORT: Key = key(BASIC, 30);
    const OWN_NAME: Key = key(REPORTED, 4);
    const LAST_ARRIVAL: Key = key(DATES, 102);

    const fn key(group: GUID, number: u32) -> Key {
        Key { group, number }
    }

    /// IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX and IOCTL_USB_HUB_CYCLE_PORT
    const WHO_IS_THERE: u32 = 0x22_0448;
    const CYCLE_PORT: u32 = 0x22_0444;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end]).trim().to_string()
    }

    fn property(node: u32, key: &Key) -> Vec<u8> {
        let mut buffer = vec![0u8; 1024];
        let (mut size, mut kind) = (buffer.len() as u32, 0u32);
        let code = unsafe {
            CM_Get_DevNode_PropertyW(node, key, &mut kind, buffer.as_mut_ptr(), &mut size, 0)
        };
        buffer.truncate(if code == 0 { size as usize } else { 0 });
        buffer
    }

    fn property_text(node: u32, key: &Key) -> String {
        let units: Vec<u16> = property(node, key)
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        text(&units)
    }

    fn locate(id: &str) -> Option<u32> {
        let mut node = 0;
        (unsafe { CM_Locate_DevNodeW(&mut node, wide(id).as_ptr(), 0) } == 0).then_some(node)
    }

    fn parent(node: u32) -> Option<u32> {
        let mut up = 0;
        (unsafe { CM_Get_Parent(&mut up, node, 0) } == 0).then_some(up)
    }

    fn id_of(node: u32) -> String {
        let mut buffer = [0u16; 260];
        unsafe { CM_Get_Device_IDW(node, buffer.as_mut_ptr(), buffer.len() as u32, 0) };
        text(&buffer)
    }

    /// Where a hub can be opened. `None` when the device is not a hub.
    fn hub_path(id: &str) -> Option<String> {
        let id = wide(id);
        let mut len = 0u32;
        unsafe {
            if CM_Get_Device_Interface_List_SizeW(&mut len, &HUB, id.as_ptr(), 0) != 0 || len < 2 {
                return None;
            }
            let mut buffer = vec![0u16; len as usize];
            if CM_Get_Device_Interface_ListW(&HUB, id.as_ptr(), buffer.as_mut_ptr(), len, 0) != 0 {
                return None;
            }
            Some(text(&buffer)).filter(|p| !p.is_empty())
        }
    }

    /// The kinds of a device and of everything it consists of.
    fn kinds(node: u32, depth: u32, found: &mut Vec<String>) {
        for key in [&CLASS, &SERVICE] {
            let kind = property_text(node, key);
            if !kind.is_empty() {
                found.push(kind);
            }
        }
        if depth == 0 {
            return;
        }
        let mut child = 0;
        if unsafe { CM_Get_Child(&mut child, node, 0) } != 0 {
            return;
        }
        loop {
            kinds(child, depth - 1, found);
            let mut next = 0;
            if unsafe { CM_Get_Sibling(&mut next, child, 0) } != 0 {
                return;
            }
            child = next;
        }
    }

    /// "048D:5702" from "USB\VID_048D&PID_5702\6&28CF390B&0&14"
    pub(super) fn numbers(id: &str) -> Option<String> {
        let id = id.to_uppercase();
        let after = |mark: &str| {
            id.split_once(mark)
                .and_then(|(_, rest)| rest.get(..4))
                .filter(|n| n.chars().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_string)
        };
        Some(format!("{}:{}", after("VID_")?, after("PID_")?))
    }

    pub fn list() -> Vec<Device> {
        const PRESENT_USB: u32 = 0x101;
        let filter = wide("USB");
        let mut len = 0u32;
        let mut buffer;
        unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), PRESENT_USB) != 0 {
                return Vec::new();
            }
            // A little more, in case something is plugged in right now
            len += 1024;
            buffer = vec![0u16; len as usize];
            if CM_Get_Device_ID_ListW(filter.as_ptr(), buffer.as_mut_ptr(), len, PRESENT_USB) != 0 {
                return Vec::new();
            }
        }
        buffer
            .split(|c| *c == 0)
            .filter(|id| !id.is_empty())
            .filter_map(|id| {
                let id = String::from_utf16_lossy(id);
                let node = locate(&id)?;
                // Parts of a device have the device as their parent, not a hub
                hub_path(&id_of(parent(node)?))?;
                if hub_path(&id).is_some() {
                    return None;
                }
                let mut parts = Vec::new();
                let light = numbers(&id).is_some_and(|n| is_board_light(&n));
                if light {
                    parts.push("light".to_string());
                }
                kinds(node, 6, &mut parts);
                let (what, care) = judge(&parts);
                let name = if light {
                    "Motherboard lights".to_string()
                } else {
                    [&OWN_NAME, &FRIENDLY_NAME, &DESCRIPTION]
                        .iter()
                        .map(|k| property_text(node, k))
                        .find(|n| !n.is_empty())
                        .unwrap_or_else(|| "Unknown device".to_string())
                };
                Some(Device {
                    id,
                    name,
                    what,
                    care,
                })
            })
            .collect()
    }

    pub fn connected_at(id: &str) -> Option<u64> {
        let time = property(locate(id)?, &LAST_ARRIVAL);
        Some(u64::from_le_bytes(time.get(..8)?.try_into().ok()?))
    }

    pub fn came_back(id: &str, before: Option<u64>) -> bool {
        connected_at(id).is_some_and(|now| before.is_none_or(|b| now > b))
    }

    pub fn replug(id: &str) -> bool {
        let Some(node) = locate(id) else { return false };
        let Some(path) = parent(node).and_then(|p| hub_path(&id_of(p))) else {
            return false;
        };
        let port = property(node, &PORT);
        let Some(port) = port.get(..4).and_then(|b| b.try_into().ok()) else {
            return false;
        };
        let port = u32::from_le_bytes(port);
        const WRITE: u32 = 0x4000_0000;
        const SHARED: u32 = 3;
        unsafe {
            let hub = CreateFileW(
                wide(&path).as_ptr(),
                WRITE,
                SHARED,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if hub == INVALID_HANDLE_VALUE {
                return false;
            }
            // Is it really the right one that is plugged in there?
            let mut there = [0u8; 512];
            there[..4].copy_from_slice(&port.to_le_bytes());
            let mut used = 0u32;
            let len = there.len() as u32;
            let known = DeviceIoControl(
                hub,
                WHO_IS_THERE,
                there.as_ptr().cast(),
                len,
                there.as_mut_ptr().cast(),
                len,
                &mut used,
                std::ptr::null_mut(),
            ) != 0;
            let found = format!(
                "{:04X}:{:04X}",
                u16::from_le_bytes([there[12], there[13]]),
                u16::from_le_bytes([there[14], there[15]])
            );
            // A device that hangs badly has no numbers any more
            let right = known && (numbers(id) == Some(found) || id.contains("VID_0000"));
            let mut ask = [port, 0u32];
            let ok = right
                && DeviceIoControl(
                    hub,
                    CYCLE_PORT,
                    ask.as_ptr().cast(),
                    8,
                    ask.as_mut_ptr().cast(),
                    8,
                    &mut used,
                    std::ptr::null_mut(),
                ) != 0;
            CloseHandle(hub);
            ok
        }
    }

    /// Starts this program once more with administrator rights and waits for it.
    pub fn ask_and_run(ids: &str) -> Result<(), String> {
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
        const KEEP_HANDLE: u32 = 0x40;
        const REFUSED: u32 = 1223;
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        let program = wide(&program.to_string_lossy());
        let verb = wide("runas");
        let words = wide(&format!("{} \"{}\"", super::COMMAND, ids));
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = KEEP_HANDLE;
            info.lpVerb = verb.as_ptr();
            info.lpFile = program.as_ptr();
            info.lpParameters = words.as_ptr();
            if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
                return Err(match GetLastError() {
                    REFUSED => "Windows needs your Yes for this.".to_string(),
                    code => format!("Windows did not start it (error {}).", code),
                });
            }
            WaitForSingleObject(info.hProcess, 120_000);
            CloseHandle(info.hProcess);
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{is_board_light, judge, Device};
    use std::path::{Path, PathBuf};

    /// The pictures for the guides are taken with a made-up folder.
    fn root() -> PathBuf {
        #[cfg(debug_assertions)]
        if let Some(folder) = std::env::var_os("APG_USB_FOLDER") {
            return folder.into();
        }
        PathBuf::from("/sys/bus/usb/devices")
    }

    fn read(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name))
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    /// "1-4.2", but not "usb1" and not "1-4.2:1.0"
    pub(super) fn is_device(name: &str) -> bool {
        name.split_once('-').is_some_and(|(bus, port)| {
            !bus.is_empty()
                && bus.chars().all(|c| c.is_ascii_digit())
                && port.starts_with(|c: char| c.is_ascii_digit())
                && port.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
    }

    fn names(root: &Path) -> Vec<String> {
        std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect()
    }

    fn kind(part: &Path) -> &'static str {
        if part.join("net").exists() {
            return "net";
        }
        if read(part, "interface").to_lowercase().contains("mtp") {
            return "wpd";
        }
        let protocol = read(part, "bInterfaceProtocol");
        match read(part, "bInterfaceClass").as_str() {
            "08" => "diskdrive",
            "06" => "wpd",
            "01" => "media",
            "02" | "0a" => "net",
            "e0" => "bluetooth",
            "0e" => "camera",
            "07" => "printer",
            "03" if protocol == "01" => "keyboard",
            "03" if protocol == "02" => "mouse",
            "03" => "hidclass",
            _ => "",
        }
    }

    pub fn list() -> Vec<Device> {
        list_in(&root())
    }

    pub(super) fn list_in(root: &Path) -> Vec<Device> {
        let all = names(root);
        all.iter()
            .filter(|name| is_device(name))
            .filter_map(|name| {
                let folder = root.join(name);
                if read(&folder, "bDeviceClass") == "09" {
                    return None; // a hub
                }
                let numbers = format!(
                    "{}:{}",
                    read(&folder, "idVendor"),
                    read(&folder, "idProduct")
                );
                let light = is_board_light(&numbers);
                let start = format!("{}:", name);
                let mut parts: Vec<String> = all
                    .iter()
                    .filter(|n| n.starts_with(&start))
                    .map(|n| kind(&root.join(n)).to_string())
                    .collect();
                if light {
                    parts.push("light".to_string());
                }
                let (what, care) = judge(&parts);
                let own = read(&folder, "product");
                Some(Device {
                    id: name.clone(),
                    name: match (light, own.is_empty()) {
                        (true, _) => "Motherboard lights".to_string(),
                        (false, true) => format!("Device {}", numbers),
                        (false, false) => own,
                    },
                    what,
                    care,
                })
            })
            .collect()
    }

    pub fn connected_at(id: &str) -> Option<u64> {
        let folder = root().join(id);
        (read(&folder, "authorized") == "1").then_some(0)
    }

    pub fn came_back(id: &str, _before: Option<u64>) -> bool {
        connected_at(id).is_some()
    }

    pub fn replug(id: &str) -> bool {
        if !is_device(id) {
            return false;
        }
        let switch = root().join(id).join("authorized");
        let off = std::fs::write(&switch, "0").is_ok();
        std::thread::sleep(std::time::Duration::from_millis(700));
        // Always on again, whatever happened before
        std::fs::write(&switch, "1").is_ok() && off
    }

    pub fn ask_and_run(ids: &str) -> Result<(), String> {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        let status = std::process::Command::new("pkexec")
            .arg(program)
            .args([super::COMMAND, ids])
            .status()
            .map_err(|_| "This needs pkexec, which belongs to polkit.".to_string())?;
        match status.code() {
            Some(0) => Ok(()),
            Some(126 | 127) => Err("Your system needs your password for this.".to_string()),
            _ => Err("Not every device accepted it.".to_string()),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    use super::Device;

    pub fn list() -> Vec<Device> {
        Vec::new()
    }

    pub fn connected_at(_id: &str) -> Option<u64> {
        None
    }

    pub fn came_back(_id: &str, _before: Option<u64>) -> bool {
        false
    }

    pub fn replug(_id: &str) -> bool {
        false
    }

    pub fn ask_and_run(_ids: &str) -> Result<(), String> {
        Err("Not available on this system.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(list: &[&str]) -> (&'static str, Care) {
        judge(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn drives_and_phones_are_never_touched() {
        assert_eq!(kinds(&["USB", "USBSTOR", "DiskDrive"]).1, Care::Keep);
        assert_eq!(kinds(&["SCSIAdapter", "UASPStor"]).1, Care::Keep);
        assert_eq!(kinds(&["WPD", "WUDFWpdMtp"]).1, Care::Keep);
        assert_eq!(kinds(&["HIDClass", "Battery"]).1, Care::Keep);
        // A keyboard with a drive inside is a drive
        assert_eq!(kinds(&["Keyboard", "HIDClass", "DiskDrive"]).1, Care::Keep);
    }

    #[test]
    fn devices_have_a_kind() {
        assert_eq!(kinds(&["Net"]), ("Network", Care::Network));
        assert_eq!(kinds(&["Bluetooth", "Net"]).0, "Bluetooth");
        assert_eq!(kinds(&["USB", "MEDIA", "HIDClass"]), ("Sound", Care::Fine));
        assert_eq!(kinds(&["HIDClass", "light"]), ("Lights", Care::Fine));
        assert_eq!(kinds(&["USB"]), ("Other", Care::Fine));
        assert!(is_board_light("048D:5702") && !is_board_light("046d:081b"));
    }

    #[test]
    fn a_list_cannot_carry_commands() {
        assert!(is_plain_id(r"USB\VID_048D&PID_5702\6&28CF390B&0&14"));
        assert!(is_plain_id("1-4.2"));
        for bad in ["", "a b", "x\" & calc", "a|b", "../../etc", "a;b"] {
            assert!(!is_plain_id(bad), "{}", bad);
        }
        // Something that is not plugged in cannot be restarted
        assert_eq!(restart("not-there"), 1);
        assert_eq!(restart(""), 0);
    }

    #[cfg(windows)]
    #[test]
    fn numbers_come_from_the_name() {
        let id = r"USB\VID_048D&PID_5702\6&28CF390B&0&14";
        assert_eq!(system::numbers(id).as_deref(), Some("048D:5702"));
        assert_eq!(system::numbers(r"USB\ROOT_HUB30\5&201A262C"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_devices_are_listed() {
        for (name, ok) in [
            ("1-4", true),
            ("1-4.2", true),
            ("usb1", false),
            ("1-4:1.0", false),
            ("1-0:1.0", false),
            ("..", false),
        ] {
            assert_eq!(system::is_device(name), ok, "{}", name);
        }

        let root = std::env::temp_dir().join(format!("apg-usb-{}", std::process::id()));
        let put = |path: &str, text: &str| {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        put("usb1/bDeviceClass", "09\n");
        put("1-1/bDeviceClass", "09\n");
        put("1-2/product", "Fast drive\n");
        put("1-2:1.0/bInterfaceClass", "08\n");
        put("1-3/idVendor", "048d\n");
        put("1-3/idProduct", "5702\n");
        put("1-3:1.0/bInterfaceClass", "03\n");
        put("1-1.1/product", "Mouse\n");
        put("1-1.1:1.0/bInterfaceClass", "03\n");
        put("1-1.1:1.0/bInterfaceProtocol", "02\n");
        let mut found: Vec<(String, &str, Care)> = system::list_in(&root)
            .into_iter()
            .map(|d| (d.name, d.what, d.care))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("Fast drive".to_string(), "Drive", Care::Keep),
                ("Motherboard lights".to_string(), "Lights", Care::Fine),
                ("Mouse".to_string(), "Mouse", Care::Fine),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
