use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeState {
    pub volume: u32,
    pub muted: bool,
    pub device_name: String,
    pub available: bool,
}

impl Default for VolumeState {
    fn default() -> Self {
        Self {
            volume: 50,
            muted: false,
            device_name: "Default Output".to_string(),
            available: false,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::VolumeState;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Duration;
    use windows::core::{implement, PCWSTR, PWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::{
        IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    };
    use windows::Win32::Media::Audio::{
        eConsole, eRender, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator,
        IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
        AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
        STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

    enum AudioCmd {
        Rebind,
        SetVolume(f32),
        StepVolume(i32),
        ToggleMute,
        GetState(Sender<VolumeState>),
        NotifyChanged { volume: u32, muted: bool },
    }

    #[derive(Clone)]
    pub struct AudioController {
        tx: Sender<AudioCmd>,
    }

    impl AudioController {
        pub fn start<F>(on_volume_change: F) -> Self
        where
            F: Fn(VolumeState) + Send + Sync + 'static,
        {
            let (tx, rx) = mpsc::channel::<AudioCmd>();
            let tx_clone = tx.clone();

            thread::Builder::new()
                .name("moeflyout-audio".to_string())
                .spawn(move || {
                    audio_thread_main(rx, tx_clone, on_volume_change);
                })
                .expect("failed to spawn audio thread");

            Self { tx }
        }

        pub fn set_volume(&self, level_percent: u32) {
            let scalar = (level_percent.min(100) as f32) / 100.0;
            let _ = self.tx.send(AudioCmd::SetVolume(scalar));
        }

        pub fn step_volume(&self, delta_percent: i32) {
            let _ = self.tx.send(AudioCmd::StepVolume(delta_percent));
        }

        pub fn toggle_mute(&self) {
            let _ = self.tx.send(AudioCmd::ToggleMute);
        }

        pub fn get_state(&self) -> VolumeState {
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(AudioCmd::GetState(reply_tx)).is_ok() {
                if let Ok(state) = reply_rx.recv_timeout(Duration::from_millis(500)) {
                    return state;
                }
            }
            VolumeState::default()
        }
    }

    #[implement(IAudioEndpointVolumeCallback)]
    struct VolumeCallback {
        tx: Sender<AudioCmd>,
    }

    impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
        fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
            if !pnotify.is_null() {
                unsafe {
                    let data = &*pnotify;
                    let volume = (data.fMasterVolume.clamp(0.0, 1.0) * 100.0).round() as u32;
                    let muted = data.bMuted.as_bool();
                    let _ = self.tx.send(AudioCmd::NotifyChanged { volume, muted });
                }
            }
            Ok(())
        }
    }

    #[implement(IMMNotificationClient)]
    struct DeviceChangeCallback {
        tx: Sender<AudioCmd>,
    }

    impl IMMNotificationClient_Impl for DeviceChangeCallback_Impl {
        fn OnDeviceStateChanged(
            &self,
            _pwstrdeviceid: &PCWSTR,
            _dwnewstate: DEVICE_STATE,
        ) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            role: ERole,
            _pwstrdefaultdeviceid: &PCWSTR,
        ) -> windows::core::Result<()> {
            if flow == eRender && role == eConsole {
                let _ = self.tx.send(AudioCmd::Rebind);
            }
            Ok(())
        }

        fn OnPropertyValueChanged(
            &self,
            _pwstrdeviceid: &PCWSTR,
            _key: &PROPERTYKEY,
        ) -> windows::core::Result<()> {
            Ok(())
        }
    }

    struct BoundEndpoint {
        endpoint: IAudioEndpointVolume,
        callback: IAudioEndpointVolumeCallback,
        device_name: String,
    }

    impl Drop for BoundEndpoint {
        fn drop(&mut self) {
            unsafe {
                let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
            }
        }
    }

    fn read_device_friendly_name(device: &IMMDevice) -> String {
        unsafe {
            if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                if let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) {
                    let text = prop.to_string();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
            }
            // Fallback to device ID if friendly name unavailable
            if let Ok(id_pwstr) = device.GetId() {
                let id_str = pwstr_to_string(id_pwstr);
                if !id_str.is_empty() {
                    return id_str;
                }
            }
        }
        "Speakers".to_string()
    }

    unsafe fn pwstr_to_string(pwstr: PWSTR) -> String {
        if pwstr.is_null() {
            return String::new();
        }
        pwstr.to_string().unwrap_or_default()
    }

    fn bind_default_endpoint(
        enumerator: &IMMDeviceEnumerator,
        tx: &Sender<AudioCmd>,
    ) -> Option<BoundEndpoint> {
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let device_name = read_device_friendly_name(&device);
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let callback: IAudioEndpointVolumeCallback =
                VolumeCallback { tx: tx.clone() }.into();
            endpoint.RegisterControlChangeNotify(&callback).ok()?;
            Some(BoundEndpoint {
                endpoint,
                callback,
                device_name,
            })
        }
    }

    fn read_endpoint_state(bound: Option<&BoundEndpoint>) -> VolumeState {
        let Some(b) = bound else {
            return VolumeState::default();
        };
        unsafe {
            let scalar = b.endpoint.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let muted = b.endpoint.GetMute().map(|m| m.as_bool()).unwrap_or(false);
            VolumeState {
                volume: (scalar.clamp(0.0, 1.0) * 100.0).round() as u32,
                muted,
                device_name: b.device_name.clone(),
                available: true,
            }
        }
    }

    fn audio_thread_main<F>(rx: Receiver<AudioCmd>, tx: Sender<AudioCmd>, on_volume_change: F)
    where
        F: Fn(VolumeState) + Send + Sync + 'static,
    {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let enumerator: Option<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();

            let device_notify: Option<IMMNotificationClient> = enumerator.as_ref().and_then(|e| {
                let cb: IMMNotificationClient = DeviceChangeCallback { tx: tx.clone() }.into();
                e.RegisterEndpointNotificationCallback(&cb).ok()?;
                Some(cb)
            });

            let mut bound = enumerator
                .as_ref()
                .and_then(|e| bind_default_endpoint(e, &tx));

            let mut last_state = read_endpoint_state(bound.as_ref());

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    AudioCmd::Rebind => {
                        // Drop old callback before binding new endpoint
                        drop(bound.take());
                        thread::sleep(Duration::from_millis(80));
                        bound = enumerator
                            .as_ref()
                            .and_then(|e| bind_default_endpoint(e, &tx));
                        last_state = read_endpoint_state(bound.as_ref());
                        if last_state.available {
                            on_volume_change(last_state.clone());
                        }
                    }
                    AudioCmd::SetVolume(scalar) => {
                        if let Some(ref b) = bound {
                            let clamped = scalar.clamp(0.0, 1.0);
                            let _ = b
                                .endpoint
                                .SetMasterVolumeLevelScalar(clamped, std::ptr::null());
                            if clamped > 0.0 && last_state.muted {
                                let _ = b.endpoint.SetMute(false, std::ptr::null());
                            }
                        }
                    }
                    AudioCmd::StepVolume(delta) => {
                        if let Some(ref b) = bound {
                            let current = read_endpoint_state(Some(b));
                            let next = (current.volume as i32 + delta).clamp(0, 100) as f32 / 100.0;
                            let _ = b
                                .endpoint
                                .SetMasterVolumeLevelScalar(next, std::ptr::null());
                            if delta > 0 && current.muted {
                                let _ = b.endpoint.SetMute(false, std::ptr::null());
                            }
                        }
                    }
                    AudioCmd::ToggleMute => {
                        if let Some(ref b) = bound {
                            let current = b.endpoint.GetMute().map(|m| m.as_bool()).unwrap_or(false);
                            let _ = b.endpoint.SetMute(!current, std::ptr::null());
                        }
                    }
                    AudioCmd::GetState(reply) => {
                        let state = read_endpoint_state(bound.as_ref());
                        last_state = state.clone();
                        let _ = reply.send(state);
                    }
                    AudioCmd::NotifyChanged { volume, muted } => {
                        let device_name = bound
                            .as_ref()
                            .map(|b| b.device_name.clone())
                            .unwrap_or_else(|| "Speakers".to_string());
                        let next_state = VolumeState {
                            volume,
                            muted,
                            device_name,
                            available: bound.is_some(),
                        };
                        if next_state.volume != last_state.volume
                            || next_state.muted != last_state.muted
                            || next_state.device_name != last_state.device_name
                        {
                            last_state = next_state.clone();
                            on_volume_change(next_state);
                        }
                    }
                }
            }

            drop(bound.take());
            if let (Some(e), Some(cb)) = (enumerator, device_notify) {
                let _ = e.UnregisterEndpointNotificationCallback(&cb);
            }
            CoUninitialize();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::VolumeState;

    #[derive(Clone)]
    pub struct AudioController;

    impl AudioController {
        pub fn start<F>(_on_volume_change: F) -> Self
        where
            F: Fn(VolumeState) + Send + Sync + 'static,
        {
            Self
        }

        pub fn set_volume(&self, _level_percent: u32) {}
        pub fn step_volume(&self, _delta_percent: i32) {}
        pub fn toggle_mute(&self) {}
        pub fn get_state(&self) -> VolumeState {
            VolumeState::default()
        }
    }
}

pub use imp::AudioController;
