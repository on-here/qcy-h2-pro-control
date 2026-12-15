//! Volumen del sistema (WASAPI). Es el volumen del audio de Windows, el mismo
//! que mueve la tecla de volumen.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        // Si el hilo ya inicializo COM con otro modo, el error no importa.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        Some(volume)
    }
}

pub fn get_percent() -> Option<u8> {
    let volume = endpoint()?;
    unsafe {
        let level = volume.GetMasterVolumeLevelScalar().ok()?;
        Some((level * 100.0).round().clamp(0.0, 100.0) as u8)
    }
}

pub fn set_percent(percent: u8) -> bool {
    let Some(volume) = endpoint() else {
        return false;
    };
    unsafe {
        volume
            .SetMasterVolumeLevelScalar(percent.min(100) as f32 / 100.0, std::ptr::null())
            .is_ok()
    }
}
