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
    MicMuteToggle,
    MediaKey,
}

#[cfg(windows)]
mod imp {
    use super::{KeyboardEvent, LockKeyEvent, LockKeyKind};
    use parking_lot::Mutex;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::OnceLock;
    use std::thread;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, VK_CAPITAL, VK_CONTROL, VK_INSERT, VK_M,
        VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_MENU,
        VK_NUMLOCK, VK_PAUSE, VK_SCROLL, VK_SHIFT, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, KillTimer, SetTimer, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct HookState {
        tx: Sender<KeyboardEvent>,
        pressed_locks: [bool; 4],
        pressed_mic: bool,
        pending_timers: HashMap<usize, LockKeyKind>,
    }

    static HOOK_STATE: OnceLock<Mutex<HookState>> = OnceLock::new();
    static INTERCEPT_VOLUME_KEYS: AtomicBool = AtomicBool::new(true);
    static MEDIA_KEYS_ENABLED: AtomicBool = AtomicBool::new(false);
    // 0 = disabled, 1 = ctrl+alt+m, 2 = ctrl+shift+m, 3 = alt+m, 4 = pause
    static MIC_HOTKEY_MODE: AtomicU8 = AtomicU8::new(1);

    pub fn set_intercept_volume_keys(enabled: bool) {
        INTERCEPT_VOLUME_KEYS.store(enabled, Ordering::Relaxed);
    }

    pub fn set_media_keys_enabled(enabled: bool) {
        MEDIA_KEYS_ENABLED.store(enabled, Ordering::Relaxed);
    }

    pub fn set_mic_hotkey(enabled: bool, preset: &str) {
        let code = if !enabled {
            0
        } else {
            match preset {
                "ctrl+alt+m" => 1,
                "ctrl+shift+m" => 2,
                "alt+m" => 3,
                "pause" => 4,
                _ => 0,
            }
        };
        MIC_HOTKEY_MODE.store(code, Ordering::Relaxed);
    }

    fn is_vk_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    fn matches_mic_hotkey(vk: u16) -> bool {
        let mode = MIC_HOTKEY_MODE.load(Ordering::Relaxed);
        match mode {
            1 => {
                vk == VK_M.0
                    && is_vk_down(VK_CONTROL.0 as i32)
                    && is_vk_down(VK_MENU.0 as i32)
                    && !is_vk_down(VK_SHIFT.0 as i32)
            }
            2 => {
                vk == VK_M.0
                    && is_vk_down(VK_CONTROL.0 as i32)
                    && is_vk_down(VK_SHIFT.0 as i32)
                    && !is_vk_down(VK_MENU.0 as i32)
            }
            3 => {
                vk == VK_M.0
                    && is_vk_down(VK_MENU.0 as i32)
                    && !is_vk_down(VK_CONTROL.0 as i32)
                    && !is_vk_down(VK_SHIFT.0 as i32)
            }
            4 => vk == VK_PAUSE.0,
            _ => false,
        }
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
                // 1. Lock keys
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
                }
                // 2. Hardware volume keys (intercepted to hide duplicate Win11 native OSD)
                else if vk == VK_VOLUME_UP.0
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
                        if is_down || is_up {
                            return LRESULT(1);
                        }
                    } else if is_down {
                        let tx = state_lock.lock().tx.clone();
                        let _ = tx.send(KeyboardEvent::VolumeKeyPassive);
                    }
                }
                // 3. Hardware media keys (optional GSMTC media flyout)
                else if is_down
                    && MEDIA_KEYS_ENABLED.load(Ordering::Relaxed)
                    && (vk == VK_MEDIA_PLAY_PAUSE.0
                        || vk == VK_MEDIA_NEXT_TRACK.0
                        || vk == VK_MEDIA_PREV_TRACK.0
                        || vk == VK_MEDIA_STOP.0)
                {
                    let tx = state_lock.lock().tx.clone();
                    let _ = tx.send(KeyboardEvent::MediaKey);
                }
                // 4. Configurable microphone mute hotkey
                else if is_down && matches_mic_hotkey(vk) {
                    let should_emit = {
                        let mut st = state_lock.lock();
                        if !st.pressed_mic {
                            st.pressed_mic = true;
                            true
                        } else {
                            false
                        }
                    };
                    if should_emit {
                        let tx = state_lock.lock().tx.clone();
                        let _ = tx.send(KeyboardEvent::MicMuteToggle);
                    }
                    return LRESULT(1);
                } else if is_up && (vk == VK_M.0 || vk == VK_PAUSE.0) {
                    let mut st = state_lock.lock();
                    if st.pressed_mic {
                        st.pressed_mic = false;
                        return LRESULT(1);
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
            pressed_mic: false,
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
    pub fn set_media_keys_enabled(_enabled: bool) {}
    pub fn set_mic_hotkey(_enabled: bool, _preset: &str) {}
    pub fn start_keyboard_listener<F>(_handler: F)
    where
        F: Fn(KeyboardEvent) + Send + Sync + 'static,
    {
    }
}

pub use imp::{
    set_intercept_volume_keys, set_media_keys_enabled, set_mic_hotkey, start_keyboard_listener,
};
