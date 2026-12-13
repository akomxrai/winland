//! Минимальный разбор `.lnk` (MS-SHLLINK): путь цели из блока LinkInfo.
//! Нужен, чтобы понять, какой `.exe` стоит за ярлыком из меню «Пуск» (для индикатора «запущено»).
//! Ярлыки без LinkInfo (UWP, «рекламируемые» MSI) не разбираются — вернётся `None`.

fn u16le(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

fn read_ansi_z(d: &[u8], o: usize) -> Option<String> {
    let tail = d.get(o..)?;
    let end = tail.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&tail[..end]).into_owned())
}

fn read_utf16_z(d: &[u8], o: usize) -> Option<String> {
    let tail = d.get(o..)?;
    let mut units = Vec::new();
    for pair in tail.chunks_exact(2) {
        let u = u16::from_le_bytes([pair[0], pair[1]]);
        if u == 0 {
            return Some(String::from_utf16_lossy(&units));
        }
        units.push(u);
    }
    None
}

/// Полный путь цели ярлыка (`C:\Program Files\...\app.exe`).
pub fn target_path(d: &[u8]) -> Option<String> {
    if u32le(d, 0)? != 0x4C {
        return None;
    }
    let flags = u32le(d, 0x14)?;
    let mut pos = 0x4C;

    if flags & 0x01 != 0 {
        // HasLinkTargetIDList: u16 размер + список
        pos += 2 + u16le(d, pos)? as usize;
    }
    if flags & 0x02 == 0 {
        return None; // нет LinkInfo
    }

    let li = pos;
    let li_size = u32le(d, li)? as usize;
    if li.checked_add(li_size)? > d.len() {
        return None;
    }
    let header_size = u32le(d, li + 4)?;
    let li_flags = u32le(d, li + 8)?;
    if li_flags & 0x01 == 0 {
        return None; // только сетевой путь
    }

    let base_off = u32le(d, li + 16)? as usize;
    let suffix_off = u32le(d, li + 24)? as usize;
    let (base_uni, suffix_uni) = if header_size >= 0x24 {
        (u32le(d, li + 28)? as usize, u32le(d, li + 32)? as usize)
    } else {
        (0, 0)
    };

    let base = if base_uni != 0 {
        read_utf16_z(d, li + base_uni)?
    } else {
        read_ansi_z(d, li + base_off)?
    };
    let suffix = if suffix_uni != 0 {
        read_utf16_z(d, li + suffix_uni).unwrap_or_default()
    } else if suffix_off != 0 {
        read_ansi_z(d, li + suffix_off).unwrap_or_default()
    } else {
        String::new()
    };

    let full = format!("{base}{suffix}");
    (!full.is_empty()).then_some(full)
}

#[cfg(test)]
mod tests {
    use super::target_path;

    fn utf16z(s: &str) -> Vec<u8> {
        s.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect()
    }

    /// Собирает минимальный .lnk с IDList и LinkInfo (с юникод-путём или только ANSI).
    fn build(base: &str, suffix: &str, unicode: bool, with_idlist: bool) -> Vec<u8> {
        let mut d = vec![0u8; 0x4C];
        d[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        let mut flags = 0x02u32;
        if with_idlist {
            flags |= 0x01;
        }
        d[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        if with_idlist {
            d.extend_from_slice(&4u16.to_le_bytes());
            d.extend_from_slice(&[1, 2, 3, 4]);
        }

        let header_size: u32 = if unicode { 0x24 } else { 0x1C };
        let base_a: Vec<u8> = base.bytes().chain(Some(0)).collect();
        let suf_a: Vec<u8> = suffix.bytes().chain(Some(0)).collect();
        let base_u = utf16z(base);
        let suf_u = utf16z(suffix);

        let base_a_off = header_size;
        let suf_a_off = base_a_off + base_a.len() as u32;
        let base_u_off = suf_a_off + suf_a.len() as u32;
        let suf_u_off = base_u_off + base_u.len() as u32;
        let total = if unicode { suf_u_off + suf_u.len() as u32 } else { suf_a_off + suf_a.len() as u32 };

        let mut li = Vec::new();
        li.extend_from_slice(&total.to_le_bytes());
        li.extend_from_slice(&header_size.to_le_bytes());
        li.extend_from_slice(&1u32.to_le_bytes()); // VolumeIDAndLocalBasePath
        li.extend_from_slice(&0u32.to_le_bytes()); // VolumeIDOffset
        li.extend_from_slice(&base_a_off.to_le_bytes());
        li.extend_from_slice(&0u32.to_le_bytes()); // CommonNetworkRelativeLinkOffset
        li.extend_from_slice(&suf_a_off.to_le_bytes());
        if unicode {
            li.extend_from_slice(&base_u_off.to_le_bytes());
            li.extend_from_slice(&suf_u_off.to_le_bytes());
        }
        li.extend_from_slice(&base_a);
        li.extend_from_slice(&suf_a);
        if unicode {
            li.extend_from_slice(&base_u);
            li.extend_from_slice(&suf_u);
        }
        d.extend_from_slice(&li);
        d
    }

    #[test]
    fn ansi_path() {
        let d = build(r"C:\Program Files\App\app.exe", "", false, true);
        assert_eq!(target_path(&d).as_deref(), Some(r"C:\Program Files\App\app.exe"));
    }

    #[test]
    fn unicode_path_preferred() {
        let d = build(r"C:\Программы\Прога\прога.exe", "", true, true);
        assert_eq!(target_path(&d).as_deref(), Some(r"C:\Программы\Прога\прога.exe"));
    }

    #[test]
    fn path_with_suffix_and_without_idlist() {
        let d = build(r"C:\Tools", r"\x\tool.exe", true, false);
        assert_eq!(target_path(&d).as_deref(), Some(r"C:\Tools\x\tool.exe"));
    }

    #[test]
    fn rejects_garbage_and_truncated() {
        assert_eq!(target_path(&[]), None);
        assert_eq!(target_path(&[0u8; 100]), None);
        let mut d = build(r"C:\a.exe", "", true, true);
        d.truncate(d.len() - 10);
        assert_eq!(target_path(&d), None);
    }

    #[test]
    fn no_linkinfo_flag() {
        let mut d = build(r"C:\a.exe", "", true, true);
        d[0x14] &= !0x02;
        assert_eq!(target_path(&d), None);
    }
}
