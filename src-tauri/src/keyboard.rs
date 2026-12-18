use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LockKeyKind {
    CapsLock,
    NumLock,
    ScrollLock,
    Insert,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockKeyEvent {
    pub key: LockKeyKind,
    pub is_on: bool,
}

#[derive(Debug, Clone)]
pub enum KeyboardEvent {
    LockKey(LockKeyEvent),
    VolumeStepUp,
    VolumeStepDown,
    VolumeMuteToggle,
    VolumeKeyPassive,
}

#[cfg(windows)]
mod imp {
    use super::{KeyboardEvent, LockKeyEvent, LockKeyKind};
    use parking_lot::Mutex;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::OnceLock;
    use std::thread;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CAPITAL, VK_INSERT, VK_NUMLOCK, VK_SCROLL, VK_VOLUME_DOWN,
        VK_VOLUME_MUTE, VK_VOLUME_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, KillTimer, SetTimer, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct HookState {
        tx: Sender<KeyboardEvent>,
        pressed_locks: [bool; 4],
        pending_timers: HashMap<usize, LockKeyKind>,
    }

    static HOOK_STATE: OnceLock<Mutex<HookState>> = OnceLock::new();
    static INTERCEPT_VOLUME_KEYS: AtomicBool = AtomicBool::new(true);

    pub fn set_intercept_volume_keys(enabled: bool) {
        INTERCEPT_VOLUME_KEYS.store(enabled, Ordering::Relaxed);
    }

    fn lock_key_from_vk(vk: u16) -> Option<(LockKeyKind, usize)> {
        if vk == VK_CAPITAL.0 {
            Some((LockKeyKind::CapsLock, 0))
        } else if vk == VK_NUMLOCK.0 {
            Some((LockKeyKind::NumLock, 1))
        } else if vk == VK_SCROLL.0 {
            Some((LockKeyKind::ScrollLock, 2))
        } else if vk == VK_INSERT.0 {
            Some((LockKeyKind::Insert, 3))
        } else {
            None
        }
    }

    fn vk_from_lock_key(kind: LockKeyKind) -> i32 {
        match kind {
            LockKeyKind::CapsLock => VK_CAPITAL.0 as i32,
            LockKeyKind::NumLock => VK_NUMLOCK.0 as i32,
            LockKeyKind::ScrollLock => VK_SCROLL.0 as i32,
            LockKeyKind::Insert => VK_INSERT.0 as i32,
        }
    }

    unsafe extern "system" fn lock_state_timer_proc(
        _hwnd: HWND,
        _msg: u32,
        timer_id: usize,
        _time: u32,
    ) {
        let _ = KillTimer(HWND::default(), timer_id);

        let Some(state_lock) = HOOK_STATE.get() else {
            return;
        };

        let (kind, tx) = {
            let mut st = state_lock.lock();
            (st.pending_timers.remove(&timer_id), st.tx.clone())
        };

        if let Some(key) = kind {
            let vk = vk_from_lock_key(key);
            let is_on = (GetKeyState(vk) & 1) != 0;
            let _ = tx.send(KeyboardEvent::LockKey(LockKeyEvent { key, is_on }));
        }
    }

    unsafe extern "system" fn ll_keyboard_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let msg = wparam.0 as u32;
            let vk = kb.vkCode as u16;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

            if let Some(state_lock) = HOOK_STATE.get() {
                if let Some((kind, idx)) = lock_key_from_vk(vk) {
                    if is_down {
                        let should_schedule = {
                            let mut st = state_lock.lock();
                            if !st.pressed_locks[idx] {
                                st.pressed_locks[idx] = true;
                                true
                            } else {
                                false
                            }
                        };
                        if should_schedule {
                            let timer_id = SetTimer(
                                HWND::default(),
                                0,
                                25,
                                Some(lock_state_timer_proc),
                            );
                            if timer_id != 0 {
                                state_lock.lock().pending_timers.insert(timer_id, kind);
                            }
                        }
                    } else if is_up {
                        state_lock.lock().pressed_locks[idx] = false;
                    }
                } else if vk == VK_VOLUME_UP.0
                    || vk == VK_VOLUME_DOWN.0
                    || vk == VK_VOLUME_MUTE.0
                {
                    let intercept = INTERCEPT_VOLUME_KEYS.load(Ordering::Relaxed);
                    if intercept {
                        if is_down {
                            let ev = if vk == VK_VOLUME_UP.0 {
                                KeyboardEvent::VolumeStepUp
                            } else if vk == VK_VOLUME_DOWN.0 {
                                KeyboardEvent::VolumeStepDown
                            } else {
                                KeyboardEvent::VolumeMuteToggle
                            };
                            let tx = state_lock.lock().tx.clone();
                            let _ = tx.send(ev);
                        }
                        // Consume both down & up so Windows Shell does NOT show duplicate native OSD
                        if is_down || is_up {
                            return LRESULT(1);
                        }
                    } else if is_down {
                        let tx = state_lock.lock().tx.clone();
                        let _ = tx.send(KeyboardEvent::VolumeKeyPassive);
                    }
                }
            }
        }

        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }

    pub fn start_keyboard_listener<F>(handler: F)
    where
        F: Fn(KeyboardEvent) + Send + Sync + 'static,
    {
        let (tx, rx) = mpsc::channel::<KeyboardEvent>();

        let _ = HOOK_STATE.set(Mutex::new(HookState {
            tx,
            pressed_locks: [false; 4],
            pending_timers: HashMap::new(),
        }));

        thread::Builder::new()
            .name("moeflyout-kb-dispatch".to_string())
            .spawn(move || {
                while let Ok(ev) = rx.recv() {
                    handler(ev);
                }
            })
            .expect("failed to spawn keyboard dispatcher thread");

        thread::Builder::new()
            .name("moeflyout-kb-hook".to_string())
            .spawn(|| unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0);
                let Ok(hhook) = hook else {
                    return;
                };

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let _ = UnhookWindowsHookEx(hhook);
            })
            .expect("failed to spawn keyboard hook thread");
    }
}

#[cfg(not(windows))]
mod imp {
    use super::KeyboardEvent;

    pub fn set_intercept_volume_keys(_enabled: bool) {}

    pub fn start_keyboard_listener<F>(_handler: F)
    where
        F: Fn(KeyboardEvent) + Send + Sync + 'static,
    {
    }
}

pub use imp::{set_intercept_volume_keys, start_keyboard_listener};
