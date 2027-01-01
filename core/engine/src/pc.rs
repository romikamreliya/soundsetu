//! What SoundSetu changes in Windows: the speaker is silent while its sound plays on the phone
//! (Windows still lets us record what would have been played), the default microphone and speaker,
//! and starting together with Windows. It also finds apps that do not use the default microphone.

/// An app that records from another microphone than the one SoundSetu fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrongMic {
    /// For the user, like "Chrome".
    pub app: String,
    /// The address of its microphone settings, for browsers. They only open when the user types
    /// it. Empty for other apps.
    pub settings: String,
}

impl WrongMic {
    #[cfg(any(windows, test))]
    fn new(program: &str) -> Self {
        let file = program.rsplit('\\').next().unwrap_or_default();
        let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
        // browsers keep their own list of microphones and do not follow Windows
        let (app, settings) = match name.to_lowercase().as_str() {
            "chrome" => ("Chrome".into(), "chrome://settings/content/microphone"),
            "msedge" => ("Edge".into(), "edge://settings/content/microphone"),
            _ => {
                let mut letters = name.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                (first.chain(letters).collect(), "")
            }
        };
        Self {
            app,
            settings: settings.into(),
        }
    }
}

#[cfg(windows)]
mod windows_only {
    use std::{
        ffi::c_void,
        ptr::null,
        sync::{
            atomic::{AtomicBool, Ordering::Relaxed},
            mpsc, Arc,
        },
        thread,
    };

    use anyhow::{Context, Result};
    use windows::{
        core::{implement, w, Interface, Owned, GUID, HRESULT, HSTRING, PCWSTR, PWSTR},
        Win32::{
            Devices::FunctionDiscovery::PKEY_Device_DeviceDesc,
            Foundation::PROPERTYKEY,
            Media::Audio::{
                eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
                ERole,
                Endpoints::{
                    IAudioEndpointVolume, IAudioEndpointVolumeCallback,
                    IAudioEndpointVolumeCallback_Impl,
                },
                IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
                MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE_ACTIVE,
            },
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree,
                    StructuredStorage::PROPVARIANT, CLSCTX_ALL, COINIT_MULTITHREADED,
                    STGM_READWRITE,
                },
                Registry::{
                    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
                    RRF_RT_REG_SZ,
                },
                Threading::{
                    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                    PROCESS_QUERY_LIMITED_INFORMATION,
                },
                Variant::VT_LPWSTR,
            },
        },
    };
    use windows_core::{interface, IUnknown, IUnknown_Vtbl};

    use super::WrongMic;

    /// Changes the default devices. Microsoft does not document it, but every tool that switches
    /// speakers uses it, and it is the same since Windows 7. Only the last function is called; the
    /// others keep its place in the table.
    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: IUnknown {
        unsafe fn unused0(&self) -> HRESULT;
        unsafe fn unused1(&self) -> HRESULT;
        unsafe fn unused2(&self) -> HRESULT;
        unsafe fn unused3(&self) -> HRESULT;
        unsafe fn unused4(&self) -> HRESULT;
        unsafe fn unused5(&self) -> HRESULT;
        unsafe fn unused6(&self) -> HRESULT;
        unsafe fn unused7(&self) -> HRESULT;
        unsafe fn unused8(&self) -> HRESULT;
        unsafe fn unused9(&self) -> HRESULT;
        unsafe fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    }
    const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    fn use_com() {
        // SAFETY: a plain call. A thread that already uses COM in another way is fine too.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }

    fn devices() -> Result<IMMDeviceEnumerator> {
        use_com();
        // SAFETY: plain COM call.
        Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? })
    }

    fn id(device: &IMMDevice) -> Result<String> {
        // SAFETY: the text is copied before it is freed.
        unsafe {
            let id = device.GetId()?;
            let text = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            Ok(text?)
        }
    }

    fn volume(device: &IMMDevice) -> Result<IAudioEndpointVolume> {
        // SAFETY: a valid device, and the type decides which interface is asked for.
        Ok(unsafe { device.Activate(CLSCTX_ALL, None)? })
    }

    /// Mute the default speaker. Returns its id, or `None` if the user had muted it already.
    pub fn mute() -> Result<Option<String>> {
        // SAFETY: COM objects are valid here.
        unsafe {
            let device = devices()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let volume = volume(&device)?;
            if volume.GetMute()?.as_bool() {
                return Ok(None);
            }
            volume.SetMute(true, null())?;
            Ok(Some(id(&device)?))
        }
    }

    pub fn unmute(id: &str) -> Result<()> {
        // SAFETY: as in `mute`.
        unsafe {
            let device = devices()?.GetDevice(&HSTRING::from(id))?;
            volume(&device)?.SetMute(false, null())?;
        }
        Ok(())
    }

    /// Windows calls this when somebody changes the volume or the mute of the speaker.
    #[implement(IAudioEndpointVolumeCallback)]
    struct Changed(mpsc::Sender<bool>);

    impl IAudioEndpointVolumeCallback_Impl for Changed_Impl {
        fn OnNotify(&self, now: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
            // SAFETY: Windows gives valid data, or nothing.
            if unsafe { now.as_ref() }.is_some_and(|now| !now.bMuted.as_bool()) {
                // it must not be changed in here, so the thread does it
                let _ = self.0.send(true);
            }
            Ok(())
        }
    }

    /// Mutes the speaker again at once whenever something turns it on, like the volume keys of a
    /// keyboard. Dropping it ends that, and leaves the speaker as it is.
    pub struct KeepMuted {
        pub id: String,
        was_on: Arc<AtomicBool>,
        /// `true`: look at the speaker. `false`: stop.
        tell: mpsc::Sender<bool>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl KeepMuted {
        pub fn start(id: String) -> Result<Self> {
            let (tell, told) = mpsc::channel();
            let (ready_tx, ready) = mpsc::channel();
            let was_on = Arc::new(AtomicBool::new(false));
            let (speaker, changed, on) = (id.clone(), Changed(tell.clone()), was_on.clone());
            let thread = thread::Builder::new()
                .name("soundsetu-mute".into())
                .spawn(move || {
                    let open = || -> Result<_> {
                        // SAFETY: COM objects are valid here, and stay on this thread.
                        unsafe {
                            let device = devices()?.GetDevice(&HSTRING::from(speaker))?;
                            let volume = volume(&device)?;
                            let changed: IAudioEndpointVolumeCallback = changed.into();
                            volume.RegisterControlChangeNotify(&changed)?;
                            Ok((volume, changed))
                        }
                    };
                    let (volume, changed) = match open() {
                        Ok(all) => all,
                        Err(e) => return drop(ready_tx.send(Err(e))),
                    };
                    let _ = ready_tx.send(Ok(()));
                    while told.recv() == Ok(true) {
                        // SAFETY: as above.
                        unsafe {
                            if volume.GetMute().is_ok_and(|m| !m.as_bool())
                                && volume.SetMute(true, null()).is_ok()
                            {
                                on.store(true, Relaxed);
                            }
                        }
                    }
                    // SAFETY: it was registered above.
                    let _ = unsafe { volume.UnregisterControlChangeNotify(&changed) };
                })?;
            let keeper = Self {
                id,
                was_on,
                tell,
                thread: Some(thread),
            };
            ready.recv().context("the thread stopped")??;
            // it may have changed just before
            let _ = keeper.tell.send(true);
            Ok(keeper)
        }

        /// Whether the speaker was turned on since the last call.
        pub fn was_on(&self) -> bool {
            self.was_on.swap(false, Relaxed)
        }
    }

    impl Drop for KeepMuted {
        fn drop(&mut self) {
            let _ = self.tell.send(false);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// The default microphone, and the one for calls. Windows keeps two.
    pub fn default_mics() -> Result<(String, String)> {
        let devices = devices()?;
        // SAFETY: as in `mute`.
        let get = |role| unsafe { id(&devices.GetDefaultAudioEndpoint(eCapture, role)?) };
        Ok((get(eConsole)?, get(eCommunications)?))
    }

    fn set_default(id: &str, roles: &[ERole]) -> Result<()> {
        use_com();
        // SAFETY: the interface is described above, and the text lives during the calls.
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
            let id = HSTRING::from(id);
            for role in roles {
                policy
                    .set_default_endpoint(PCWSTR(id.as_ptr()), *role)
                    .ok()
                    .context("change the default device")?;
            }
        }
        Ok(())
    }

    /// Make this the speaker of Windows.
    pub fn use_speaker(id: &str) -> Result<()> {
        set_default(id, &[eConsole, eMultimedia, eCommunications])
    }

    /// Make this the microphone of Windows.
    pub fn use_mic(id: &str) -> Result<()> {
        set_default(id, &[eConsole, eMultimedia, eCommunications])
    }

    /// Undo `use_mic`, except where the user has chosen something else since.
    pub fn give_mic_back(id: &str, before: &(String, String)) -> Result<()> {
        let now = default_mics()?;
        if now.0 == id {
            set_default(&before.0, &[eConsole, eMultimedia])?;
        }
        if now.1 == id {
            set_default(&before.1, &[eCommunications])?;
        }
        Ok(())
    }

    /// The name of the driver, which Windows shows in brackets.
    const DRIVER_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
        pid: 6,
    };

    fn text(text: &str) -> Result<PROPVARIANT> {
        // `PROPVARIANT::from` makes another kind of text, and with that the device disappears
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut value = PROPVARIANT::default();
        // SAFETY: the memory is big enough, and `value` frees it.
        unsafe {
            let memory = CoTaskMemAlloc(text.len() * 2).cast::<u16>();
            anyhow::ensure!(!memory.is_null(), "no memory");
            memory.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let inner = &mut *value.Anonymous.Anonymous;
            inner.vt = VT_LPWSTR;
            inner.Anonymous.pwszVal = PWSTR(memory);
        }
        Ok(value)
    }

    /// Call a microphone or speaker "name (driver)", like the sound settings of Windows do. This
    /// does not need an administrator. An empty `driver` would make the device unusable.
    pub fn rename(id: &str, name: &str, driver: &str) -> Result<()> {
        // SAFETY: COM objects are valid here.
        unsafe {
            let device = devices()?.GetDevice(&HSTRING::from(id))?;
            let store = device.OpenPropertyStore(STGM_READWRITE)?;
            store.SetValue(&PKEY_Device_DeviceDesc, &text(name)?)?;
            store.SetValue(&DRIVER_NAME, &text(driver)?)?;
            store.Commit()?;
        }
        Ok(())
    }

    /// The apps that record from this device right now.
    fn listeners(device: &IMMDevice) -> Result<Vec<u32>> {
        let mut found = Vec::new();
        // SAFETY: COM objects are valid here.
        unsafe {
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(i)?.cast()?;
                if session.GetState()? == AudioSessionStateActive {
                    found.push(session.GetProcessId()?);
                }
            }
        }
        Ok(found)
    }

    fn program(process: u32) -> Result<String> {
        let mut text = [0u16; 1024];
        let mut length = text.len() as u32;
        // SAFETY: Windows writes at most `length` characters, and `Owned` closes the process.
        unsafe {
            let process = Owned::new(OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                process,
            )?);
            let text = PWSTR(text.as_mut_ptr());
            QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, text, &mut length)?;
        }
        Ok(String::from_utf16(&text[..length as usize])?)
    }

    /// An app that records from another microphone than this one, and not from this one too.
    pub fn wrong_mic(right: &str) -> Result<Option<WrongMic>> {
        let (mut good, mut others) = (vec![0, std::process::id()], Vec::new());
        // SAFETY: as above.
        unsafe {
            let all = devices()?.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let device = all.Item(i)?;
                let is_right = id(&device)? == right;
                // a device may have been unplugged in the meantime
                let found = listeners(&device).unwrap_or_default();
                if is_right { &mut good } else { &mut others }.extend(found);
            }
        }
        let wrong = others.into_iter().filter(|p| !good.contains(p));
        Ok(wrong.flat_map(program).map(|p| WrongMic::new(&p)).next())
    }

    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: PCWSTR = w!("SoundSetu");

    pub fn starts_with_windows() -> bool {
        // SAFETY: only asks whether the value is there.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
        }
        .is_ok()
    }

    pub fn start_with_windows(on: bool) -> Result<()> {
        if !on {
            // SAFETY: the names are constant. Nothing to delete is fine.
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) };
            return Ok(());
        }
        let app = std::env::current_exe()?;
        let line = HSTRING::from(format!("\"{}\" --background", app.display()));
        // the text ends with a zero that counts
        let bytes = (line.len() as u32 + 1) * 2;
        let text = Some(line.as_ptr().cast::<c_void>());
        // SAFETY: `text` points to `bytes` bytes that live during the call.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, text, bytes) }.ok()?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Nothing changes: the speaker that is the default already is chosen again.
        #[test]
        fn windows_accepts_the_default_speaker() {
            // PCs without any sound device, like build servers, have nothing to choose
            let Ok(now) = devices()
                .and_then(|d| unsafe { Ok(d.GetDefaultAudioEndpoint(eRender, eConsole)?) })
            else {
                return;
            };
            let now = id(&now).unwrap();
            set_default(&now, &[eConsole]).unwrap();
            assert!(set_default("nonsense", &[eConsole]).is_err());
        }
    }
}

#[cfg(windows)]
pub use windows_only::*;

#[cfg(not(windows))]
mod elsewhere {
    use anyhow::Result;

    use super::WrongMic;

    pub fn wrong_mic(_: &str) -> Result<Option<WrongMic>> {
        Ok(None)
    }
    pub fn rename(_: &str, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    pub fn mute() -> Result<Option<String>> {
        Ok(None)
    }
    pub fn unmute(_: &str) -> Result<()> {
        Ok(())
    }
    pub struct KeepMuted {
        pub id: String,
    }
    impl KeepMuted {
        pub fn start(id: String) -> Result<Self> {
            Ok(Self { id })
        }
        pub fn was_on(&self) -> bool {
            false
        }
    }
    pub fn use_speaker(_: &str) -> Result<()> {
        Ok(())
    }
    pub fn default_mics() -> Result<(String, String)> {
        anyhow::bail!("only on Windows")
    }
    pub fn use_mic(_: &str) -> Result<()> {
        Ok(())
    }
    pub fn give_mic_back(_: &str, _: &(String, String)) -> Result<()> {
        Ok(())
    }
    pub fn starts_with_windows() -> bool {
        false
    }
    pub fn start_with_windows(_: bool) -> Result<()> {
        Ok(())
    }
}

#[cfg(not(windows))]
pub use elsewhere::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_have_names_that_users_know() {
        let chrome = WrongMic::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        assert_eq!(chrome.app, "Chrome");
        assert_eq!(chrome.settings, "chrome://settings/content/microphone");
        let other = WrongMic::new(r"D:\Apps\zoom.exe");
        assert_eq!((other.app.as_str(), other.settings.as_str()), ("Zoom", ""));
    }
}
