//! Иконки приложений: Win32 (`SHGetFileInfoW` -> `HICON` -> пиксели через GDI) -> PNG -> Base64.

use std::{ffi::c_void, io::Cursor, mem::size_of};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, RgbaImage, imageops::FilterType};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        Graphics::Gdi::{
            BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            GetObjectW, HGDIOBJ, ReleaseDC,
        },
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        UI::{
            Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW},
            WindowsAndMessaging::{
                DestroyIcon, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, GetIconInfo, HICON, ICONINFO, SMTO_ABORTIFHUNG,
                SendMessageTimeoutW, WM_GETICON,
            },
        },
    },
    core::PCWSTR,
};

/// Сторона итогового PNG. Показываем иконки в баре примерно 20 css-px, а 32px даёт чёткую
/// картинку и на масштабе 125–150 %. Чтобы получить ровно 24×24 — поменяйте значение.
pub const ICON_SIZE: u32 = 32;

thread_local! {
    /// Оболочке (`SHGetFileInfoW`, ярлыки `.lnk`) нужен COM в потоке. Команды Tauri теперь идут в рабочих потоках
    /// без COM, поэтому инициализируем его один раз на поток.
    static COM_READY: () = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    };
}

/// PNG иконки файла (`.exe`, `.lnk`, …) в Base64. `None`, если иконку получить не удалось.
pub fn png_base64(path: &str) -> Option<String> {
    COM_READY.with(|_| ());
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info as *mut SHFILEINFOW),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let pixels = hicon_to_rgba(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        let (w, h, rgba) = pixels?;
        encode_png(w, h, rgba)
    }
}

/// PNG из готового `HICON` (иконки трея). Дескриптор не уничтожается — он чужой.
pub fn hicon_png_base64(hicon: HICON) -> Option<String> {
    unsafe {
        let (w, h, rgba) = hicon_to_rgba(hicon)?;
        encode_png(w, h, rgba)
    }
}

/// Иконка самого окна (`WM_GETICON` / класс окна). Работает там, где файл exe недоступен для чтения:
/// приложения из `WindowsApps`, защищённые и запущенные от администратора процессы.
pub fn window_png_base64(hwnd: isize) -> Option<String> {
    unsafe {
        let hwnd = HWND(hwnd as *mut c_void);
        let ask = |kind: usize| -> isize {
            let mut out = 0usize;
            let _ = SendMessageTimeoutW(hwnd, WM_GETICON, WPARAM(kind), LPARAM(0), SMTO_ABORTIFHUNG, 150, Some(&mut out));
            out as isize
        };
        // ICON_BIG = 1, ICON_SMALL2 = 2, ICON_SMALL = 0
        let mut raw = ask(1);
        if raw == 0 {
            raw = ask(2);
        }
        if raw == 0 {
            raw = GetClassLongPtrW(hwnd, GCLP_HICON) as isize;
        }
        if raw == 0 {
            raw = GetClassLongPtrW(hwnd, GCLP_HICONSM) as isize;
        }
        if raw == 0 {
            raw = ask(0);
        }
        if raw == 0 {
            return None;
        }
        // Дескриптор принадлежит окну — не уничтожаем.
        let (w, h, rgba) = hicon_to_rgba(HICON(raw as *mut c_void))?;
        encode_png(w, h, rgba)
    }
}

/// `HICON` -> (ширина, высота, RGBA).
unsafe fn hicon_to_rgba(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut icon = ICONINFO::default();
        GetIconInfo(hicon, &mut icon).ok()?;
        let color = icon.hbmColor;
        let mask = icon.hbmMask;

        let result = (|| {
            if color.is_invalid() {
                return None;
            }
            let mut bm = BITMAP::default();
            let got = GetObjectW(
                HGDIOBJ(color.0),
                size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut BITMAP as *mut c_void),
            );
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                return None;
            }
            let (w, h) = (bm.bmWidth, bm.bmHeight);

            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // строки сверху вниз
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = 0; // BI_RGB

            let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
            let hdc = GetDC(None);
            let lines = GetDIBits(
                hdc,
                color,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut bi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, hdc);
            if lines == 0 {
                return None;
            }

            // BGRA -> RGBA. У старых иконок без альфа-канала делаем пиксели непрозрачными.
            let has_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
            for p in buf.chunks_exact_mut(4) {
                p.swap(0, 2);
                if !has_alpha {
                    p[3] = 255;
                }
            }
            Some((w as u32, h as u32, buf))
        })();

        if !color.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(color.0));
        }
        if !mask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(mask.0));
        }
        result
    }
}

fn encode_png(w: u32, h: u32, rgba: Vec<u8>) -> Option<String> {
    let img = RgbaImage::from_raw(w, h, rgba)?;
    let resized = image::imageops::resize(&img, ICON_SIZE, ICON_SIZE, FilterType::Lanczos3);
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(resized)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some(STANDARD.encode(png))
}
