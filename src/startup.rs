use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
use winreg::{enums::*, RegKey, RegValue};

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion";
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub name: String,
    pub command: String,
    pub system: bool,
    pub source: &'static str,
    state: Option<Vec<u8>>,
}
fn root(system: bool) -> RegKey {
    RegKey::predef(if system {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    })
}
fn approval(source: &str) -> String {
    format!(r"{BASE}\Explorer\StartupApproved\{source}")
}
fn read_state(system: bool, source: &str, name: &str) -> io::Result<Option<Vec<u8>>> {
    let result = root(system)
        .open_subkey_with_flags(approval(source), KEY_READ | KEY_WOW64_64KEY)
        .and_then(|k| k.get_raw_value(name));
    match result {
        Ok(v) if v.vtype == REG_BINARY => Ok(Some(v.bytes)),
        Ok(_) => Ok(Some(vec![])),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
impl Item {
    #[cfg(test)]
    pub fn fixture(name: &str, code: u8) -> Self {
        let mut data = vec![0; 12];
        data[0] = code;
        Self {
            name: name.into(),
            command: "demo.exe".into(),
            system: false,
            source: "Run",
            state: Some(data),
        }
    }
    #[cfg(test)]
    pub fn simulate(&mut self) -> io::Result<()> {
        self.state = Some(self.next(123)?);
        Ok(())
    }
    pub fn enabled(&self) -> Option<bool> {
        match self.state.as_deref() {
            None => Some(true),
            Some([code @ (2..=7), 0, 0, 0, ..]) if self.state.as_ref()?.len() == 12 => {
                Some(code & 1 == 0)
            }
            _ => None,
        }
    }
    pub fn label(&self) -> &str {
        match self.enabled() {
            Some(true) => "已启用",
            Some(false) => "已禁用",
            None => "未知",
        }
    }
    pub fn matches(&self, q: &str) -> bool {
        self.name.to_lowercase().contains(q) || self.command.to_lowercase().contains(q)
    }
    fn next(&self, ticks: u64) -> io::Result<Vec<u8>> {
        let disable = self
            .enabled()
            .ok_or_else(|| io::Error::other("无法识别状态"))?;
        let mut data = vec![0; 12];
        data[0] = self.state.as_ref().map_or(2, |s| s[0]) ^ 1;
        if disable {
            data[4..].copy_from_slice(&ticks.to_le_bytes());
        }
        Ok(data)
    }
    pub fn toggle(&mut self) -> io::Result<()> {
        let ticks = (SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            / 100) as u64
            + 116444736000000000;
        let bytes = self.next(ticks)?;
        let mut current = vec![];
        collect(self.system, self.source, &mut current)?;
        if !current.contains(self) {
            return Err(io::Error::other("启动项已变化，请刷新后重试"));
        }
        let (key, _) = root(self.system)
            .create_subkey_with_flags(approval(self.source), KEY_SET_VALUE | KEY_WOW64_64KEY)?;
        key.set_raw_value(
            &self.name,
            &RegValue {
                bytes: bytes.clone(),
                vtype: REG_BINARY,
            },
        )?;
        self.state = Some(bytes);
        Ok(())
    }
}
fn folder(system: bool) -> io::Result<PathBuf> {
    unsafe {
        let mut p = std::ptr::null_mut();
        let id = if system {
            FOLDERID_CommonStartup
        } else {
            FOLDERID_Startup
        };
        let hr = SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut p);
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr & 0xffff));
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        Ok(path.into())
    }
}
fn collect(system: bool, source: &'static str, out: &mut Vec<Item>) -> io::Result<()> {
    let mut add = |name: String, command: String| {
        if !name.is_empty() && !command.trim().is_empty() {
            let state = read_state(system, source, &name).unwrap_or_else(|_| Some(vec![]));
            out.push(Item {
                name,
                command,
                system,
                source,
                state,
            });
        }
    };
    if source == "StartupFolder" {
        for entry in fs::read_dir(folder(system)?)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                continue;
            }
            if let Some(n) = entry.file_name().to_str() {
                if !n.eq_ignore_ascii_case("desktop.ini") {
                    add(n.into(), entry.path().display().to_string())
                }
            }
        }
    } else {
        let view = if source == "Run32" {
            KEY_WOW64_32KEY
        } else {
            KEY_WOW64_64KEY
        };
        let key = root(system).open_subkey_with_flags(format!(r"{BASE}\Run"), KEY_READ | view)?;
        for pair in key.enum_values() {
            let (name, value) = pair?;
            if matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) {
                add(name, value.to_string())
            }
        }
    }
    Ok(())
}
pub fn scan() -> (Vec<Item>, Vec<String>) {
    let mut items = vec![];
    let mut errors = vec![];
    for system in [false, true] {
        for source in ["Run", "Run32", "StartupFolder"] {
            if !system && source == "Run32" {
                continue;
            }
            if let Err(e) = collect(system, source, &mut items) {
                if e.kind() != io::ErrorKind::NotFound {
                    errors.push(format!("{source}: {e}"))
                }
            }
        }
    }
    items.sort_by_key(|i| i.name.to_lowercase());
    (items, errors)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Item {
        Item {
            name: "Test".into(),
            command: "C:\\Apps\\demo.exe".into(),
            source: "Run",
            system: false,
            state: None,
        }
    }
    #[test]
    fn switches() {
        for code in [2, 4, 6] {
            let mut i = sample();
            if code != 2 {
                let mut b = vec![0; 12];
                b[0] = code;
                i.state = Some(b)
            }
            assert_eq!(i.enabled(), Some(true));
            let data = i.next(123).unwrap();
            assert_eq!(data[0], code + 1);
            assert_eq!(&data[4..], &123u64.to_le_bytes());
            i.state = Some(data);
            assert_eq!(i.enabled(), Some(false));
            let restored = i.next(999).unwrap();
            assert_eq!(restored[0], code);
            assert_eq!(&restored[1..], &[0; 11]);
        }
    }
    #[test]
    fn refuses_unknown() {
        for data in [vec![], vec![2], vec![9; 12], vec![2; 12]] {
            let mut i = sample();
            i.state = Some(data);
            assert!(i.next(0).is_err())
        }
    }
    #[test]
    fn search() {
        let i = sample();
        assert!(i.matches("test") && i.matches("apps") && !i.matches("other"))
    }
}
