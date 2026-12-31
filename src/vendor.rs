//! Isolated x64 worker for the tested Xiaomi 5.8.1.140 performance module.
//! Never load the vendor C++ ABI in the tray process. Reject unknown builds.
use super::{locate, status, wide_path};
use std::{
    ffi::c_void,
    fs,
    io::Read,
    os::windows::fs::OpenOptionsExt,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU8, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE},
    System::LibraryLoader::*,
};

const SHA: [u8; 32] = [
    0x17, 0x8B, 0x02, 0x63, 0x63, 0xC1, 0x86, 0x87, 0x1E, 0x36, 0xDF, 0xF7, 0xDC, 0x28, 0x23, 0x2D,
    0xE6, 0x21, 0x31, 0x9C, 0x03, 0xD6, 0xBE, 0x18, 0x44, 0x73, 0x2C, 0x51, 0xCB, 0xC1, 0xC4, 0x89,
];
type Ptr = *mut c_void;
type Create = unsafe extern "system" fn(i32, Ptr, Ptr) -> Ptr;
type Destroy = unsafe extern "system" fn(Ptr);
type Execute = unsafe extern "system" fn(Ptr, *const MsvcStr, i64) -> bool;
type InitLog = unsafe extern "system" fn(*const MsvcStr, bool, u32, u32, u32);
// MSVC x64 std::basic_string. Requests are borrowed, long, nul-terminated
// literals. The vendor only receives const references during Execute.
#[repr(C)]
struct MsvcStr {
    buf: [usize; 2],
    len: usize,
    cap: usize,
}
impl MsvcStr {
    fn borrowed<T>(s: &[T]) -> Self {
        let len = s.len() - 1;
        assert!(len * size_of::<T>() >= 16);
        Self {
            buf: [s.as_ptr() as usize, 0],
            len,
            cap: len,
        }
    }
    unsafe fn bytes(&self) -> &[u8] {
        if self.len > 2048 || self.len > self.cap {
            return &[];
        }
        let p = if self.cap < 16 {
            self.buf.as_ptr().cast()
        } else {
            self.buf[0] as *const u8
        };
        if p.is_null() {
            return &[];
        }
        std::slice::from_raw_parts(p, self.len)
    }
}
static MODE: AtomicU8 = AtomicU8::new(2);
unsafe extern "system" fn ignore() -> usize {
    0
}
unsafe extern "system" fn success(
    _: Ptr,
    method: *const MsvcStr,
    response: *const MsvcStr,
    _: i64,
) -> usize {
    if !method.is_null() && !response.is_null() && (*method).bytes() == b"get_charging_protect" {
        let mode = match (*response).bytes() {
            br#"{"code":0,"data":{"mode":0},"message":""}"# => 0,
            br#"{"code":0,"data":{"mode":1},"message":""}"# => 1,
            _ => 2,
        };
        MODE.store(mode, Ordering::Release);
    }
    0
}
pub(super) fn run(enable: bool) -> u8 {
    let Ok(exe) = locate() else { return 2 };
    let dll = exe.with_file_name("SvrCModule.dll");
    let Ok(mut file) = fs::OpenOptions::new().read(true).share_mode(1).open(&dll) else {
        return 2;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(22306008) {
        return 2;
    }
    let mut hash = [0; 32];
    let mut bytes = Vec::with_capacity(22306008);
    if file.read_to_end(&mut bytes).is_err() {
        return 2;
    };
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            bytes.as_ptr(),
            bytes.len() as u32,
            hash.as_mut_ptr(),
            32,
        )
    } != 0
        || hash != SHA
    {
        return 2;
    }
    drop(bytes);
    unsafe {
        let lib = LoadLibraryExW(
            wide_path(&dll).as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if lib.is_null() {
            return 3;
        }
        macro_rules! resolve {
            ($name:literal,$ty:ty) => {{
                let Some(f) = GetProcAddress(lib, concat!($name, "\0").as_ptr()) else {
                    return 3;
                };
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(f)
            }};
        }
        let init=resolve!("?InitLog@ModuleFactory@sc@@SAXAEAV?$basic_string@_WU?$char_traits@_W@std@@V?$allocator@_W@2@@std@@_NKKK@Z",InitLog);
        let create=resolve!("?CreateModule@ModuleFactory@sc@@SAPEAVIModule@2@W4ModuleType@2@PEAVIModuleCallback@2@PEAVIConfig@2@@Z",Create);
        let destroy = resolve!(
            "?DestroyModule@ModuleFactory@sc@@SAXPEAVIModule@2@@Z",
            Destroy
        );
        let log = super::wide("C:\\ProgramData\\MI\\SvrCModule\\log\\svrc_log.txt");
        init(&MsvcStr::borrowed(&log), false, 1, 1, 1048576);
        // The module calls back on background threads. Keep the callback object
        // alive until the isolated worker exits, even after DestroyModule.
        let mut table = [ignore as *const (); 12];
        table[1] = success as *const ();
        let callbacks = Box::into_raw(Box::new(Box::leak(Box::new(table)).as_ptr()));
        let module = create(18, callbacks.cast(), null_mut());
        if module.is_null() {
            return 3;
        }
        let vtable = *(module as *const *const *const ());
        let execute = std::mem::transmute::<*const (), Execute>(*vtable.add(1));
        let send = |data: &[u8]| execute(module, &MsvcStr::borrowed(data), -1);
        let mode = if enable {
            b"{\"method\":\"set_charging_protect\",\"params\":{\"mode\":1}}\0"
        } else {
            b"{\"method\":\"set_charging_protect\",\"params\":{\"mode\":0}}\0"
        };
        let mut result = 4;
        // Let the vendor finish its initial sync, then read the policy back
        // independently instead of trusting just the registry write.
        thread::sleep(Duration::from_millis(40));
        if send(mode) {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(55));
                if status().protected != Some(enable) {
                    continue;
                }
                if !send(b"{\"method\":\"get_charging_protect\",\"params\":{}}\0") {
                    break;
                }
                for _ in 0..20 {
                    thread::sleep(Duration::from_millis(5));
                    if MODE.load(Ordering::Acquire) == u8::from(enable)
                        && status().protected == Some(enable)
                    {
                        result = 0;
                        break;
                    }
                }
                if result == 0 {
                    break;
                }
            }
        }
        destroy(module);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_only_accepts_confirmed_vendor_response() {
        let method = MsvcStr::borrowed(b"get_charging_protect\0");
        for (json, expected) in [
            (
                &b"{\"code\":0,\"data\":{\"mode\":1},\"message\":\"\"}\0"[..],
                1,
            ),
            (
                &b"{\"code\":0,\"data\":{\"mode\":0},\"message\":\"\"}\0"[..],
                0,
            ),
            (
                &b"{\"code\":1,\"data\":{\"mode\":1},\"message\":\"\"}\0"[..],
                2,
            ),
        ] {
            unsafe {
                success(null_mut(), &method, &MsvcStr::borrowed(json), -1);
            }
            assert_eq!(MODE.load(Ordering::Acquire), expected);
        }
    }
}
