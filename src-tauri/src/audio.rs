//! Микшер громкости: общая громкость устройства по умолчанию + громкость по приложениям
//! (WASAPI: `IAudioSessionManager2` / `ISimpleAudioVolume`).
//!
//! Весь COM-код выполняется в одном выделенном потоке, инициализированном как MTA
//! (`COINIT_MULTITHREADED`). Команды Tauri отправляют туда замыкания и ждут ответ.

use std::{collections::BTreeMap, path::Path, sync::mpsc, thread};

use serde::Serialize;
use tauri::State;
use windows::{
    Win32::{
        Foundation::CloseHandle,
        Media::Audio::{
            AudioSessionStateExpired, Endpoints::IAudioEndpointVolume, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, eMultimedia, eRender,
        },
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{Interface, PWSTR},
};

const SYSTEM_SOUNDS: &str = "Системные звуки";

type Job = Box<dyn FnOnce() + Send>;

/// Дескриптор COM-потока. Лежит в состоянии Tauri.
pub struct AudioWorker {
    tx: mpsc::Sender<Job>,
}

impl AudioWorker {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            for job in rx {
                job();
            }
        });
        Self { tx }
    }

    /// Выполнить `f` в COM-потоке и дождаться результата.
    fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(Box::new(move || {
                let _ = reply_tx.send(f());
            }))
            .map_err(|e| e.to_string())?;
        reply_rx.recv().map_err(|e| e.to_string())?
    }
}

#[derive(Serialize)]
pub struct AppVolume {
    /// Имя процесса (ключ для команд).
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    /// Путь к exe (для иконки); у системных звуков нет.
    pub path: Option<String>,
}

#[derive(Serialize)]
pub struct MixerState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub apps: Vec<AppVolume>,
}

fn err(e: windows::core::Error) -> String {
    e.to_string()
}

// ---------- WASAPI ----------

unsafe fn default_device() -> Result<IMMDevice, String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
        enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(err)
    }
}

unsafe fn endpoint_volume() -> Result<IAudioEndpointVolume, String> {
    unsafe { default_device()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).map_err(err) }
}

struct Session {
    name: String,
    path: Option<String>,
    volume: ISimpleAudioVolume,
}

/// Все живые сессии устройства по умолчанию (с именем процесса).
unsafe fn sessions() -> Result<Vec<Session>, String> {
    unsafe {
        let manager = default_device()?
            .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
            .map_err(err)?;
        let list = manager.GetSessionEnumerator().map_err(err)?;
        let count = list.GetCount().map_err(err)?;

        let mut out = Vec::new();
        for i in 0..count {
            let ctl = list.GetSession(i).map_err(err)?;
            if ctl.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(false) {
                continue;
            }
            let (Ok(ctl2), Ok(volume)) =
                (ctl.cast::<IAudioSessionControl2>(), ctl.cast::<ISimpleAudioVolume>())
            else {
                continue;
            };
            let pid = ctl2.GetProcessId().unwrap_or(0);
            let (name, path) = process_info(pid);
            out.push(Session { name, path, volume });
        }
        Ok(out)
    }
}

/// `C:\...\chrome.exe` -> (`chrome`, путь к exe); PID 0 -> «Системные звуки» без пути.
fn process_info(pid: u32) -> (String, Option<String>) {
    if pid == 0 {
        return (SYSTEM_SOUNDS.to_string(), None);
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (format!("PID {pid}"), None);
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok {
            return (format!("PID {pid}"), None);
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        (name, Some(path))
    }
}

fn list() -> Result<MixerState, String> {
    unsafe {
        let endpoint = endpoint_volume()?;
        let master_volume = endpoint.GetMasterVolumeLevelScalar().map_err(err)?;
        let master_muted = endpoint.GetMute().map_err(err)?.as_bool();

        // У одного приложения бывает несколько сессий/процессов — склеиваем по имени.
        let mut grouped: BTreeMap<String, (f32, bool, Option<String>)> = BTreeMap::new();
        for s in sessions()? {
            let volume = s.volume.GetMasterVolume().map_err(err)?;
            let muted = s.volume.GetMute().map_err(err)?.as_bool();
            grouped.entry(s.name).or_insert((volume, muted, s.path));
        }

        Ok(MixerState {
            master_volume,
            master_muted,
            apps: grouped
                .into_iter()
                .map(|(name, (volume, muted, path))| AppVolume { name, volume, muted, path })
                .collect(),
        })
    }
}

fn set_master(volume: f32) -> Result<(), String> {
    unsafe {
        endpoint_volume()?
            .SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), std::ptr::null())
            .map_err(err)
    }
}

fn set_app(name: &str, volume: Option<f32>, muted: Option<bool>) -> Result<(), String> {
    unsafe {
        for s in sessions()?.into_iter().filter(|s| s.name == name) {
            if let Some(v) = volume {
                s.volume
                    .SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null())
                    .map_err(err)?;
            }
            if let Some(m) = muted {
                s.volume.SetMute(m, std::ptr::null()).map_err(err)?;
            }
        }
        Ok(())
    }
}

// ---------- команды Tauri ----------

#[tauri::command]
pub fn mixer_get(worker: State<AudioWorker>) -> Result<MixerState, String> {
    worker.run(list)
}

#[tauri::command]
pub fn mixer_set_master(worker: State<AudioWorker>, volume: f32) -> Result<(), String> {
    worker.run(move || set_master(volume))
}

#[tauri::command]
pub fn mixer_set_app_volume(
    worker: State<AudioWorker>,
    name: String,
    volume: f32,
) -> Result<(), String> {
    worker.run(move || set_app(&name, Some(volume), None))
}

#[tauri::command]
pub fn mixer_set_app_mute(
    worker: State<AudioWorker>,
    name: String,
    muted: bool,
) -> Result<(), String> {
    worker.run(move || set_app(&name, None, Some(muted)))
}

/// PNG-иконка приложения (Base64) по пути к exe. Результат кэшируется на всё время работы.
#[tauri::command]
pub async fn mixer_icon(path: String) -> Option<String> {
    use std::{
        collections::HashMap,
        sync::{Mutex, OnceLock},
    };
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if !path.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    if let Some(hit) = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&path) {
        return hit.clone();
    }
    let p = path.clone();
    let icon = tauri::async_runtime::spawn_blocking(move || crate::icons::png_base64(&p)).await.ok().flatten();
    cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(path, icon.clone());
    icon
}
