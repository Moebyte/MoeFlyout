use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicState {
    pub muted: bool,
    pub device_name: String,
    pub available: bool,
}

impl Default for MicState {
    fn default() -> Self {
        Self {
            muted: false,
            device_name: "Microphone".to_string(),
            available: false,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{AudioDeviceInfo, MicState, VolumeState};
    use std::ffi::c_void;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Duration;
    use windows::core::{implement, GUID, HRESULT, PCWSTR, PWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::Endpoints::{
        IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    };
    use windows::Win32::Media::Audio::{
        eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice,
        IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
        AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

    // Standard Windows Vista+ PolicyConfig COM CLSID & IID used by EarTrumpet / SoundSwitch
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    #[repr(C)]
    struct PolicyConfigVtbl {
        // IUnknown (0..2)
        query_interface: *const c_void,
        add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        // IPolicyConfig (3..12)
        _slots_3_to_12: [*const c_void; 10],
        // Slot 13: HRESULT SetDefaultEndpoint(PCWSTR wszDeviceId, ERole role)
        set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    }

    #[repr(C)]
    struct PolicyConfigObj {
        vtbl: *const PolicyConfigVtbl,
    }

    unsafe fn set_default_audio_endpoint(device_id: &str) -> Result<(), String> {
        // Use raw CoCreateInstance via windows::Win32::System::Com::CoCreateInstance?
        // Actually CoCreateInstance in windows-rs takes a COM interface type; call ole32 directly.
        #[link(name = "ole32")]
        extern "system" {
            fn CoCreateInstance(
                rclsid: *const GUID,
                punkouter: *mut c_void,
                dwclscontext: u32,
                riid: *const GUID,
                ppv: *mut *mut c_void,
            ) -> HRESULT;
        }

        let mut raw: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_POLICY_CONFIG,
            std::ptr::null_mut(),
            CLSCTX_ALL.0,
            &IID_POLICY_CONFIG,
            &mut raw,
        );
        if hr.is_err() || raw.is_null() {
            return Err(format!("PolicyConfig unavailable: {hr:?}"));
        }

        let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
        let obj = raw as *mut PolicyConfigObj;
        let vtbl = &*(*obj).vtbl;

        let r1 = (vtbl.set_default_endpoint)(raw, PCWSTR(wide.as_ptr()), eConsole);
        let _ = (vtbl.set_default_endpoint)(raw, PCWSTR(wide.as_ptr()), eMultimedia);
        let _ = (vtbl.set_default_endpoint)(raw, PCWSTR(wide.as_ptr()), eCommunications);
        (vtbl.release)(raw);

        if r1.is_ok() {
            Ok(())
        } else {
            Err(format!("SetDefaultEndpoint failed: {r1:?}"))
        }
    }

    enum AudioCmd {
        Rebind,
        SetVolume(f32),
        StepVolume(i32),
        ToggleMute,
        GetState(Sender<VolumeState>),
        ListDevices(Sender<Vec<AudioDeviceInfo>>),
        SetDefaultDevice(String, Sender<Result<(), String>>),
        ToggleMicMute(Sender<MicState>),
        GetMicState(Sender<MicState>),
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

        pub fn list_output_devices(&self) -> Vec<AudioDeviceInfo> {
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(AudioCmd::ListDevices(reply_tx)).is_ok() {
                if let Ok(list) = reply_rx.recv_timeout(Duration::from_millis(600)) {
                    return list;
                }
            }
            Vec::new()
        }

        pub fn set_default_output_device(&self, device_id: String) -> Result<(), String> {
            let (reply_tx, reply_rx) = mpsc::channel();
            self.tx
                .send(AudioCmd::SetDefaultDevice(device_id, reply_tx))
                .map_err(|_| "Audio thread closed".to_string())?;
            reply_rx
                .recv_timeout(Duration::from_millis(800))
                .map_err(|_| "Timed out switching audio device".to_string())?
        }

        pub fn toggle_mic_mute(&self) -> MicState {
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(AudioCmd::ToggleMicMute(reply_tx)).is_ok() {
                if let Ok(state) = reply_rx.recv_timeout(Duration::from_millis(600)) {
                    return state;
                }
            }
            MicState::default()
        }

        pub fn get_mic_state(&self) -> MicState {
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(AudioCmd::GetMicState(reply_tx)).is_ok() {
                if let Ok(state) = reply_rx.recv_timeout(Duration::from_millis(500)) {
                    return state;
                }
            }
            MicState::default()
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
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const c_void));
        s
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

    fn enumerate_render_devices(enumerator: Option<&IMMDeviceEnumerator>) -> Vec<AudioDeviceInfo> {
        let Some(e) = enumerator else {
            return Vec::new();
        };
        unsafe {
            let default_id = e
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| d.GetId().ok())
                .map(|p| pwstr_to_string(p))
                .unwrap_or_default();

            let Ok(col) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return Vec::new();
            };
            let count = col.GetCount().unwrap_or(0);
            let mut list = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(dev) = col.Item(i) {
                    let id = dev
                        .GetId()
                        .ok()
                        .map(|p| pwstr_to_string(p))
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    let name = read_device_friendly_name(&dev);
                    let is_default = id == default_id;
                    list.push(AudioDeviceInfo {
                        id,
                        name,
                        is_default,
                    });
                }
            }
            list
        }
    }

    fn read_or_toggle_mic(enumerator: Option<&IMMDeviceEnumerator>, toggle: bool) -> MicState {
        let Some(e) = enumerator else {
            return MicState::default();
        };
        unsafe {
            let Ok(device) = e.GetDefaultAudioEndpoint(eCapture, eConsole) else {
                return MicState::default();
            };
            let device_name = read_device_friendly_name(&device);
            let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
                return MicState::default();
            };
            let current = ep.GetMute().map(|m| m.as_bool()).unwrap_or(false);
            let muted = if toggle {
                let next = !current;
                let _ = ep.SetMute(next, std::ptr::null());
                ep.GetMute().map(|m| m.as_bool()).unwrap_or(next)
            } else {
                current
            };
            MicState {
                muted,
                device_name,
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
                    AudioCmd::ListDevices(reply) => {
                        let _ = reply.send(enumerate_render_devices(enumerator.as_ref()));
                    }
                    AudioCmd::SetDefaultDevice(id, reply) => {
                        let res = set_default_audio_endpoint(&id);
                        let _ = reply.send(res);
                    }
                    AudioCmd::ToggleMicMute(reply) => {
                        let _ = reply.send(read_or_toggle_mic(enumerator.as_ref(), true));
                    }
                    AudioCmd::GetMicState(reply) => {
                        let _ = reply.send(read_or_toggle_mic(enumerator.as_ref(), false));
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
    use super::{AudioDeviceInfo, MicState, VolumeState};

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
        pub fn list_output_devices(&self) -> Vec<AudioDeviceInfo> {
            Vec::new()
        }
        pub fn set_default_output_device(&self, _device_id: String) -> Result<(), String> {
            Ok(())
        }
        pub fn toggle_mic_mute(&self) -> MicState {
            MicState::default()
        }
        pub fn get_mic_state(&self) -> MicState {
            MicState::default()
        }
    }
}

pub use imp::AudioController;
