//! While PC sound plays on the phone, the PC's own speaker is silent. Windows still lets us
//! record what would have been played.

#[cfg(windows)]
mod windows_speaker {
    use anyhow::Result;
    use windows::{
        core::HSTRING,
        Win32::{
            Media::Audio::{
                eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator,
                MMDeviceEnumerator,
            },
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
            },
        },
    };

    fn devices() -> Result<IMMDeviceEnumerator> {
        // SAFETY: plain COM calls. A thread that already uses COM in another way is fine too.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
        }
    }

    fn volume(device: &IMMDevice) -> Result<IAudioEndpointVolume> {
        // SAFETY: a valid device, and the type decides which interface is asked for.
        Ok(unsafe { device.Activate(CLSCTX_ALL, None)? })
    }

    /// Mute the default speaker. Returns its id, or `None` if the user had muted it already.
    pub fn mute() -> Result<Option<String>> {
        // SAFETY: COM objects are valid here; the id is copied before it is freed.
        unsafe {
            let device = devices()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let volume = volume(&device)?;
            if volume.GetMute()?.as_bool() {
                return Ok(None);
            }
            volume.SetMute(true, std::ptr::null())?;
            let id = device.GetId()?;
            let text = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            Ok(Some(text?))
        }
    }

    pub fn unmute(id: &str) -> Result<()> {
        // SAFETY: as in `mute`.
        unsafe {
            let device = devices()?.GetDevice(&HSTRING::from(id))?;
            volume(&device)?.SetMute(false, std::ptr::null())?;
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use windows_speaker::{mute, unmute};

#[cfg(not(windows))]
pub fn mute() -> anyhow::Result<Option<String>> {
    Ok(None)
}

#[cfg(not(windows))]
pub fn unmute(_: &str) -> anyhow::Result<()> {
    Ok(())
}
