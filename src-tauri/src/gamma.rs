//! Ночной свет: цветовая температура экрана через `SetDeviceGammaRamp`.
//! Работает только для основного монитора. Windows отвергает слишком «кривые» рампы,
//! поэтому диапазон ограничен 3400–6500 K (синий канал не ниже ~0.5).

use std::ffi::c_void;

use windows::Win32::{
    Graphics::Gdi::{GetDC, ReleaseDC},
    UI::ColorSystem::SetDeviceGammaRamp,
};

pub const NEUTRAL_K: u32 = 6500;
pub const WARMEST_K: u32 = 3400;

/// Приближение чёрного тела (Tanner Helland) -> множители каналов 0..1.
fn kelvin_to_rgb(kelvin: f64) -> [f64; 3] {
    let t = kelvin / 100.0;
    let r = if t <= 66.0 { 255.0 } else { 329.698727446 * (t - 60.0).powf(-0.1332047592) };
    let g = if t <= 66.0 {
        99.4708025861 * t.ln() - 161.1195681661
    } else {
        288.1221695283 * (t - 60.0).powf(-0.0755148492)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.5177312231 * (t - 10.0).ln() - 305.0447927307
    };
    [r, g, b].map(|c| (c / 255.0).clamp(0.0, 1.0))
}

fn apply(mult: [f64; 3]) -> Result<(), String> {
    let mut ramp = [[0u16; 256]; 3];
    for (ch, row) in ramp.iter_mut().enumerate() {
        for (i, v) in row.iter_mut().enumerate() {
            *v = ((i as f64 / 255.0) * mult[ch] * 65535.0).round().clamp(0.0, 65535.0) as u16;
        }
    }

    unsafe {
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return Err("не удалось получить контекст экрана".into());
        }
        let ok = SetDeviceGammaRamp(hdc, ramp.as_ptr() as *const c_void).as_bool();
        ReleaseDC(None, hdc);
        if ok {
            Ok(())
        } else {
            Err("драйвер отклонил гамма-рампу".into())
        }
    }
}

pub fn set_temperature(kelvin: u32) -> Result<(), String> {
    let k = kelvin.clamp(WARMEST_K, NEUTRAL_K);
    if k >= NEUTRAL_K {
        apply([1.0; 3])
    } else {
        apply(kelvin_to_rgb(k as f64))
    }
}

/// Вернуть нейтральную гамму (вызывается при выходе).
pub fn reset() {
    let _ = apply([1.0; 3]);
}

#[tauri::command]
pub fn set_night_light(kelvin: u32) -> Result<(), String> {
    set_temperature(kelvin)
}
