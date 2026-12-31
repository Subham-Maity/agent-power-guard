//! Game controllers. The system does not count them as someone using the PC.

use std::time::Instant;

/// Buttons and sticks, in the same scale for every controller: -32768 to 32767.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct View {
    buttons: u32,
    axes: [i32; 6],
}

/// A worn stick moves a little by itself.
const REAL_MOVE: i32 = 8000;

/// True when someone pressed or moved something since the last time it was true.
fn used(last: &mut View, now: View) -> bool {
    let moved = last
        .axes
        .iter()
        .zip(&now.axes)
        .any(|(a, b)| (a - b).abs() > REAL_MOVE);
    if last.buttons != now.buttons || moved {
        *last = now;
        return true;
    }
    false
}

#[derive(Default)]
pub struct Pads {
    last_used: Option<Instant>,
    system: system::Pads,
}

impl Pads {
    /// Seconds since a controller was used, if one was.
    pub fn idle_secs(&mut self) -> Option<u32> {
        if self.system.used() {
            self.last_used = Some(Instant::now());
        }
        self.last_used.map(|t| t.elapsed().as_secs() as u32)
    }
}

#[cfg(windows)]
mod system {
    use super::{used, View};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct State {
        packet: u32,
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        sticks: [i16; 4],
    }
    type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;

    pub struct Pads {
        get: Option<GetState>,
        seen: [Option<View>; 4],
        /// Asking for a controller that is not there is slow.
        next_search: Instant,
    }

    impl Default for Pads {
        fn default() -> Self {
            // Not every Windows has this file, so the app must start without it.
            let name: Vec<u16> = "xinput1_4.dll\0".encode_utf16().collect();
            let get = unsafe {
                let dll = LoadLibraryW(name.as_ptr());
                if dll.is_null() {
                    None
                } else {
                    GetProcAddress(dll, c"XInputGetState".as_ptr().cast())
                        .map(|f| std::mem::transmute::<_, GetState>(f))
                }
            };
            Self {
                get,
                seen: [None; 4],
                next_search: Instant::now(),
            }
        }
    }

    impl Pads {
        pub fn used(&mut self) -> bool {
            let Some(get) = self.get else { return false };
            let search = Instant::now() >= self.next_search;
            if search {
                self.next_search = Instant::now() + Duration::from_secs(10);
            }
            let mut any = false;
            for (i, seen) in self.seen.iter_mut().enumerate() {
                if seen.is_none() && !search {
                    continue;
                }
                let mut state = State::default();
                if unsafe { get(i as u32, &mut state) } != 0 {
                    *seen = None;
                    continue;
                }
                let [a, b, c, d] = state.sticks.map(i32::from);
                let now = View {
                    buttons: state.buttons as u32,
                    axes: [
                        a,
                        b,
                        c,
                        d,
                        state.left_trigger as i32 * 128,
                        state.right_trigger as i32 * 128,
                    ],
                };
                match seen {
                    Some(last) => any |= used(last, now),
                    None => *seen = Some(now),
                }
            }
            any
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{used, View};
    use std::collections::HashMap;
    use std::fs::File;
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    const O_NONBLOCK: i32 = 0o4000;

    #[derive(Default)]
    pub struct Pads {
        open: HashMap<u8, (File, View, View)>,
        next_search: Option<Instant>,
    }

    impl Pads {
        pub fn used(&mut self) -> bool {
            if self.next_search.is_none_or(|t| Instant::now() >= t) {
                self.next_search = Some(Instant::now() + Duration::from_secs(10));
                for i in 0..8u8 {
                    if self.open.contains_key(&i) {
                        continue;
                    }
                    let file = File::options()
                        .read(true)
                        .custom_flags(O_NONBLOCK)
                        .open(format!("/dev/input/js{}", i));
                    if let Ok(file) = file {
                        self.open
                            .insert(i, (file, View::default(), View::default()));
                    }
                }
            }
            let mut any = false;
            self.open.retain(|_, (file, last, now)| {
                let mut event = [0u8; 8];
                loop {
                    match file.read(&mut event) {
                        Ok(8) => {
                            // The first events only say how things stand.
                            let first = event[6] & 0x80 != 0;
                            read_event(&event, now);
                            if first {
                                *last = *now;
                            } else {
                                any |= used(last, *now);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
                        _ => return false,
                    }
                }
            });
            any
        }
    }

    /// Time (4 bytes), value (2), kind (1: button, 2: stick) and number.
    pub(super) fn read_event(event: &[u8; 8], view: &mut View) {
        let value = i16::from_le_bytes([event[4], event[5]]);
        let number = event[7] as usize;
        match event[6] & 0x7f {
            1 if number < 32 => {
                view.buttons &= !(1 << number);
                view.buttons |= u32::from(value != 0) << number;
            }
            2 if number < view.axes.len() => view.axes[number] = value as i32,
            _ => {}
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    #[derive(Default)]
    pub struct Pads;
    impl Pads {
        pub fn used(&mut self) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drifting_stick_is_nobody() {
        let mut last = View::default();
        for i in 0..200 {
            let mut now = View::default();
            now.axes[0] = 1500 + (i % 7) * 400;
            assert!(!used(&mut last, now));
        }
    }

    #[test]
    fn buttons_and_real_moves_count() {
        let mut last = View::default();
        let mut now = View {
            buttons: 1,
            ..Default::default()
        };
        assert!(used(&mut last, now));
        // Held down is one press.
        assert!(!used(&mut last, now));
        now.axes[3] = -30000;
        assert!(used(&mut last, now));
        assert!(!used(&mut last, now));
    }

    #[test]
    fn asking_for_controllers_never_fails() {
        let mut pads = Pads::default();
        let _ = pads.idle_secs();
        let _ = pads.idle_secs();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_events_are_read() {
        let mut view = View::default();
        system::read_event(&[0, 0, 0, 0, 1, 0, 1, 3], &mut view);
        assert_eq!(view.buttons, 8);
        system::read_event(&[0, 0, 0, 0, 0, 0, 1, 3], &mut view);
        assert_eq!(view.buttons, 0);
        system::read_event(&[0, 0, 0, 0, 0, 0x80, 2, 1], &mut view);
        assert_eq!(view.axes[1], -32768);
    }
}
