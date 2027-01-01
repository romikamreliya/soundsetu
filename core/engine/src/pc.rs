//! What SoundSetu changes in Windows: the speaker is silent while its sound plays on the phone
//! (Windows still lets us record what would have been played), the default microphone and speaker,
//! and starting together with Windows.

#[cfg(windows)]
mod windows_only {
    use std::{ffi::c_void, ptr::null};

    use anyhow::{Context, Result};
    use windows::{
        core::{w, GUID, HRESULT, HSTRING, PCWSTR},
        Win32::{
            Media::Audio::{
                eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole,
                Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator,
                MMDeviceEnumerator,
            },
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL,
                    COINIT_MULTITHREADED,
                },
                Registry::{
                    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
                    RRF_RT_REG_SZ,
                },
            },
        },
    };
    use windows_core::{interface, IUnknown, IUnknown_Vtbl};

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

    pub fn mute() -> Result<Option<String>> {
        Ok(None)
    }
    pub fn unmute(_: &str) -> Result<()> {
        Ok(())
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
