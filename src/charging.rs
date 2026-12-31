use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};

const POWER: &str = r"SOFTWARE\MI\SvrCModule\PerformanceMode\POWER";
const STARTUP: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_NAME: &str = "XiaomiChargingSwitcher";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub protected: Option<bool>,
    pub threshold: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    Protect,
    Full,
}

impl Status {
    pub fn limit(self) -> Option<u8> {
        match self.protected {
            Some(true) => self.threshold,
            Some(false) => Some(100),
            None => None,
        }
    }
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn number(name: &str) -> Option<u32> {
    let name = wide(name);
    let path = wide(POWER);
    for (hive, view) in [
        (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY),
        (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY),
        (HKEY_CURRENT_USER, 0),
    ] {
        let mut buf = [0u8; 128];
        let mut bytes = buf.len() as u32;
        let mut kind = 0;
        let result = unsafe {
            RegGetValueW(
                hive,
                path.as_ptr(),
                name.as_ptr(),
                view | RRF_RT_REG_DWORD | RRF_RT_REG_SZ | RRF_RT_REG_QWORD,
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if result != ERROR_SUCCESS {
            continue;
        }
        let parsed = match kind {
            REG_DWORD if bytes == 4 => Some(u32::from_le_bytes(buf[..4].try_into().unwrap())),
            REG_QWORD if bytes == 8 => {
                u32::try_from(u64::from_le_bytes(buf[..8].try_into().unwrap())).ok()
            }
            REG_SZ => {
                let text = buf[..bytes as usize]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .take_while(|&unit| unit != 0)
                    .collect::<Vec<_>>();
                String::from_utf16(&text)
                    .ok()
                    .and_then(|text| text.trim().parse().ok())
            }
            _ => None,
        };
        if parsed.is_some() {
            return parsed;
        }
    }
    None
}

fn threshold(code: u32) -> Option<u8> {
    match code {
        8 => Some(40),
        7 => Some(50),
        6 => Some(60),
        5 => Some(70),
        1 => Some(80),
        _ => None,
    }
}

pub fn status() -> Status {
    Status {
        protected: match number("ChargingProtect") {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        threshold: number("ChargingThreshold").and_then(threshold),
    }
}

fn manager_path() -> Option<PathBuf> {
    let mut versions = Vec::new();
    for root in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
    {
        let root = PathBuf::from(root).join(r"MI\XiaomiPCManager");
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let exe = entry.path().join("XiaomiPcManager.exe");
            if exe.is_file() {
                let name = entry.file_name();
                let version = name.to_str().and_then(|s| {
                    s.split('.')
                        .map(str::parse::<u32>)
                        .collect::<Result<Vec<_>, _>>()
                        .ok()
                });
                versions.push((version, exe));
            }
        }
    }
    versions.into_iter().max().map(|(_, path)| path)
}

fn locate() -> io::Result<PathBuf> {
    manager_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到小米电脑管家，请检查安装。"))
}

pub fn open_manager() -> io::Result<()> {
    let exe = locate()?;
    let path = wide_path(&exe);
    let parent = wide_path(exe.parent().unwrap());
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            path.as_ptr(),
            null(),
            parent.as_ptr(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "小米电脑管家未能打开（错误 {result}）。"
        )))
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn apply(action: Action) -> io::Result<()> {
    let mutex = unsafe { CreateMutexW(null(), 0, w!("Local\\XiaomiChargingSwitcher.Apply.2")) };
    if mutex.is_null() {
        return Err(io::Error::last_os_error());
    }
    let _handle = Handle(mutex);
    if !matches!(
        unsafe { WaitForSingleObject(mutex, 25_000) },
        WAIT_OBJECT_0 | WAIT_ABANDONED
    ) {
        return Err(io::Error::other("上一次切换尚未完成，请稍后再试。"));
    }
    let result = apply_locked(action);
    unsafe {
        ReleaseMutex(mutex);
    }
    result
}

fn apply_locked(action: Action) -> io::Result<()> {
    let current = status()
        .protected
        .ok_or_else(|| io::Error::other("未检测到小米电脑管家的充电保护配置。"))?;
    let enable = match action {
        Action::Toggle => !current,
        Action::Protect => true,
        Action::Full => false,
    };
    if current == enable {
        return Ok(());
    }
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut worker = Command::new(env::current_exe()?)
        .arg(if enable {
            "--worker-protect"
        } else {
            "--worker-full"
        })
        .current_dir(locate()?.parent().unwrap())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(exit) = worker.try_wait()? {
            if exit.success() && status().protected == Some(enable) {
                return Ok(());
            }
            return Err(io::Error::other(match exit.code() {
                Some(2) => "小米充电组件版本与已验证版本不符，请手动打开电脑管家设置。",
                _ => "未能通过小米接口确认充电上限，请刷新状态或手动打开电脑管家检查。",
            }));
        }
        if start.elapsed() >= Duration::from_secs(5) {
            let _ = worker.kill();
            let _ = worker.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "小米充电组件响应超时，请刷新状态。",
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}
#[path = "vendor.rs"]
mod vendor;
pub fn worker(enable: bool) -> u8 {
    if cfg!(feature = "preview") || status().protected.is_none() {
        return 1;
    }
    vendor::run(enable)
}

pub fn startup_enabled() -> bool {
    let mut size = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(STARTUP).as_ptr(),
            wide(STARTUP_NAME).as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            &mut size,
        ) == ERROR_SUCCESS
    }
}

pub fn set_startup(enabled: bool) -> io::Result<()> {
    let key = wide(STARTUP);
    let name = wide(STARTUP_NAME);
    let code = if enabled {
        let exe = env::current_exe()?;
        let mut line = vec![b'"' as u16];
        line.extend(exe.as_os_str().encode_wide());
        line.extend([b'"' as u16, 0]);
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                line.as_ptr().cast(),
                (line.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if code == ERROR_SUCCESS || (!enabled && code == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_vendor_threshold_codes() {
        assert_eq!(
            [8, 7, 6, 5, 1, 9].map(threshold),
            [Some(40), Some(50), Some(60), Some(70), Some(80), None]
        );
        assert_eq!(
            Status {
                protected: Some(false),
                threshold: Some(70)
            }
            .limit(),
            Some(100)
        );
        assert_eq!(
            Status {
                protected: Some(true),
                threshold: None
            }
            .limit(),
            None
        );
    }
}
