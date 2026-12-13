//! Статус системы для трея в баре: сеть и батарея (громкость берётся из микшера).

use std::ffi::c_void;

use serde::Serialize;
use windows::Win32::{
    NetworkManagement::IpHelper::{GET_ADAPTERS_ADDRESSES_FLAGS, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH},
    System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
};

#[derive(Serialize)]
pub struct Network {
    connected: bool,
    /// "wifi" | "ethernet" | "none"
    kind: &'static str,
}

#[derive(Serialize)]
pub struct Battery {
    percent: u8,
    charging: bool,
}

#[derive(Serialize)]
pub struct TrayStatus {
    network: Network,
    /// `None` — у компьютера нет батареи (десктоп): индикатор не показываем.
    battery: Option<Battery>,
}

const ERROR_BUFFER_OVERFLOW: u32 = 111;
/// GAA_FLAG_INCLUDE_GATEWAYS — чтобы видеть шлюз (признак реального подключения).
const GAA_INCLUDE_GATEWAYS: u32 = 0x0080;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;

fn network() -> Network {
    let none = Network { connected: false, kind: "none" };
    unsafe {
        let flags = GET_ADAPTERS_ADDRESSES_FLAGS(GAA_INCLUDE_GATEWAYS);
        let mut size = 0u32;
        let rc = GetAdaptersAddresses(0, flags, None::<*const c_void>, None, &mut size);
        if rc != ERROR_BUFFER_OVERFLOW && rc != 0 {
            return none;
        }
        // u64 — чтобы буфер был выровнен под структуру
        let mut buf: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        if GetAdaptersAddresses(0, flags, None::<*const c_void>, Some(first), &mut size) != 0 {
            return none;
        }

        let mut kind = "none";
        let mut cur = first as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            // OperStatus == 1 (IfOperStatusUp) и есть шлюз по умолчанию
            if a.OperStatus.0 == 1 && !a.FirstGatewayAddress.is_null() {
                match a.IfType {
                    IF_TYPE_WIFI => {
                        kind = "wifi";
                        break;
                    }
                    IF_TYPE_ETHERNET => kind = "ethernet",
                    _ => {}
                }
            }
            cur = a.Next;
        }
        Network { connected: kind != "none", kind }
    }
}

fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128 — батареи нет, 255 — уровень неизвестен
    if s.BatteryFlag == 128 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: s.BatteryLifePercent, charging: s.ACLineStatus == 1 })
}

#[tauri::command]
pub async fn tray_status() -> TrayStatus {
    TrayStatus { network: network(), battery: battery() }
}
