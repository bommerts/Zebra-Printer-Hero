#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::mem;
#[cfg(windows)]
use std::ptr;
use std::thread;
use std::time::Duration;

use crate::usb::{PrinterKind, PrinterStatus};
#[cfg(windows)]
use crate::win32::*;
use crate::zpl::{render_layout_monochrome, rotate_90_cw, LabelLayout, Orientation};

/// GUID_DEVINTERFACE_COMPORT: {86E0D1E0-8089-11D0-9CE4-08003E301F73}
#[cfg(windows)]
const GUID_DEVINTERFACE_COMPORT: GUID = GUID {
    data1: 0x86E0_D1E0,
    data2: 0x8089,
    data3: 0x11D0,
    data4: [0x9C, 0xE4, 0x08, 0x00, 0x3E, 0x30, 0x1F, 0x73],
};

/// ORGBRO X3 verified hardware parameters (300 dpi, 72 mm / 864 dots across head).
pub const ORGBRO_X3_DPI: u32 = 300;
pub const ORGBRO_X3_HEAD_DOTS: usize = 864;
pub const ORGBRO_X3_ROW_BYTES: usize = ORGBRO_X3_HEAD_DOTS / 8; // 108 bytes/row
const ORGBRO_ROWS_PER_FRAME: usize = 4; // 432 bytes per 0x00 raster frame
const ORGBRO_WRITE_CHUNK: usize = 240;
const ORGBRO_POST_FEED_STEPS: u16 = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgbroDevice {
    pub path: String,
    pub serial: String,
}

/// Discovers attached ORGBRO USB CDC serial printers (YICHIP FS USB, VID_0483&PID_5720).
#[cfg(windows)]
pub fn discover_orgbro_printers() -> Vec<OrgbroDevice> {
    let mut devices = Vec::new();
    unsafe {
        let dev_info = SetupDiGetClassDevsW(
            &GUID_DEVINTERFACE_COMPORT,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_info.is_null() || dev_info == INVALID_HANDLE_VALUE {
            return devices;
        }

        let mut index = 0u32;
        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: GUID_DEVINTERFACE_COMPORT,
                Flags: 0,
                Reserved: 0,
            };
            if SetupDiEnumDeviceInterfaces(
                dev_info,
                ptr::null_mut(),
                &GUID_DEVINTERFACE_COMPORT,
                index,
                &mut iface_data,
            ) == 0
            {
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut iface_data,
                ptr::null_mut(),
                0,
                &mut required_size,
                ptr::null_mut(),
            );
            if GetLastError() != ERROR_INSUFFICIENT_BUFFER || required_size < 8 {
                continue;
            }

            let mut buf = vec![0u8; required_size as usize];
            let cb_size: u32 = if mem::size_of::<usize>() == 8 { 8 } else { 6 };
            ptr::copy_nonoverlapping(cb_size.to_ne_bytes().as_ptr(), buf.as_mut_ptr(), 4);

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut iface_data,
                buf.as_mut_ptr() as *mut c_void,
                required_size,
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
            {
                continue;
            }

            let wide_bytes = &buf[4..];
            let mut wide = Vec::with_capacity(wide_bytes.len() / 2);
            for chunk in wide_bytes.chunks_exact(2) {
                wide.push(u16::from_ne_bytes([chunk[0], chunk[1]]));
            }
            let path = from_wide_slice(&wide);
            let lower = path.to_ascii_lowercase();
            // Match YICHIP FS USB serial device used by ORGBRO X3 (VID_0483&PID_5720)
            if !lower.contains("vid_0483&pid_5720") {
                continue;
            }
            let parts: Vec<&str> = path.split('#').collect();
            let serial = parts.get(2).copied().unwrap_or("").to_string();
            devices.push(OrgbroDevice { path, serial });
        }

        SetupDiDestroyDeviceInfoList(dev_info);
    }

    devices
}

/// Builds a YK/Q2 protocol frame: `64 <cmd> <seq & 0x3F> <len_lo> <len_hi> <payload> 00 00 00 00 9B`.
pub fn yk_frame(cmd: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut frame = Vec::with_capacity(10 + len);
    frame.push(0x64);
    frame.push(cmd);
    frame.push(seq & 0x3F);
    frame.push((len & 0xFF) as u8);
    frame.push(((len >> 8) & 0xFF) as u8);
    frame.extend_from_slice(payload);
    frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x9B]);
    frame
}

#[cfg(windows)]
fn open_serial(path: &str) -> Result<OwnedHandle, String> {
    let wide = to_wide(path);
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            ptr::null_mut(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return Err(format!("Could not open ORGBRO USB serial port (error {err})"));
    }
    let guard = OwnedHandle(handle);

    unsafe {
        let mut dcb = DCB {
            DCBlength: mem::size_of::<DCB>() as DWORD,
            ..Default::default()
        };
        if GetCommState(guard.0, &mut dcb) != 0 {
            dcb.BaudRate = 115_200;
            dcb.ByteSize = 8;
            dcb.Parity = 0; // NOPARITY
            dcb.StopBits = 0; // ONESTOPBIT
            // fBinary=1 (bit 0), fDtrControl=ENABLE (bits 4-5 = 1), fRtsControl=ENABLE (bits 12-13 = 1)
            dcb.fBits = 0x0001 | (1 << 4) | (1 << 12);
            SetCommState(guard.0, &mut dcb);
        }

        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: 50,
            ReadTotalTimeoutMultiplier: 0,
            ReadTotalTimeoutConstant: 350,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: 2000,
        };
        SetCommTimeouts(guard.0, &timeouts);
        PurgeComm(guard.0, PURGE_RXCLEAR | PURGE_TXCLEAR);
    }

    Ok(guard)
}

#[cfg(windows)]
fn write_all_serial(handle: &OwnedHandle, data: &[u8]) -> Result<(), String> {
    let mut offset = 0;
    while offset < data.len() {
        let mut written = 0u32;
        let ok = unsafe {
            WriteFile(
                handle.0,
                data[offset..].as_ptr() as *const c_void,
                (data.len() - offset) as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!("ORGBRO serial write error ({err})"));
        }
        if written == 0 {
            return Err("ORGBRO serial write timed out".to_string());
        }
        offset += written as usize;
    }
    Ok(())
}

#[cfg(windows)]
fn read_available_serial(handle: &OwnedHandle) -> Vec<u8> {
    let mut buf = [0u8; 2048];
    let mut read_bytes = 0u32;
    let ok = unsafe {
        ReadFile(
            handle.0,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            &mut read_bytes,
            ptr::null_mut(),
        )
    };
    if ok != 0 && read_bytes > 0 {
        buf[..read_bytes as usize].to_vec()
    } else {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
pub fn discover_orgbro_printers() -> Vec<OrgbroDevice> {
    let mut devices = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/tty") else {
        return devices;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("ttyACM") {
            continue;
        }
        let base = format!("/sys/class/tty/{name}/device/..");
        let vid = std::fs::read_to_string(format!("{base}/idVendor"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let pid = std::fs::read_to_string(format!("{base}/idProduct"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if vid == "0483" && pid == "5720" {
            let serial = std::fs::read_to_string(format!("{base}/serial"))
                .unwrap_or_default()
                .trim()
                .to_string();
            devices.push(OrgbroDevice {
                path: format!("/dev/{name}"),
                serial,
            });
        }
    }
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    devices
}

#[cfg(target_os = "linux")]
struct LinuxSerial(std::ffi::c_int);

#[cfg(target_os = "linux")]
impl Drop for LinuxSerial {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe {
                linux_tty::close(self.0);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_tty {
    use std::ffi::{c_char, c_int, c_short, c_uint, c_void};

    pub const O_RDWR: c_int = 2;
    pub const O_NOCTTY: c_int = 0x100;
    pub const O_NONBLOCK: c_int = 0x800;
    pub const TCSANOW: c_int = 0;
    pub const B115200: c_uint = 0x1002;
    pub const POLLIN: c_short = 0x001;
    pub const POLLOUT: c_short = 0x004;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Termios {
        pub c_iflag: u32,
        pub c_oflag: u32,
        pub c_cflag: u32,
        pub c_lflag: u32,
        pub c_line: u8,
        pub c_cc: [u8; 32],
        pub c_ispeed: u32,
        pub c_ospeed: u32,
    }

    #[repr(C)]
    pub struct PollFd {
        pub fd: c_int,
        pub events: c_short,
        pub revents: c_short,
    }

    extern "C" {
        pub fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        pub fn close(fd: c_int) -> c_int;
        pub fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        pub fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        pub fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
        pub fn tcgetattr(fd: c_int, termios_p: *mut Termios) -> c_int;
        pub fn tcsetattr(fd: c_int, optional_actions: c_int, termios_p: *const Termios) -> c_int;
        pub fn cfmakeraw(termios_p: *mut Termios);
        pub fn cfsetspeed(termios_p: *mut Termios, speed: c_uint) -> c_int;
    }
}

#[cfg(target_os = "linux")]
fn open_serial(path: &str) -> Result<LinuxSerial, String> {
    let cpath = std::ffi::CString::new(path).map_err(|_| "Invalid serial path".to_string())?;
    let fd = unsafe {
        linux_tty::open(
            cpath.as_ptr(),
            linux_tty::O_RDWR | linux_tty::O_NOCTTY | linux_tty::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(format!(
            "Could not open ORGBRO serial port {path}: {}",
            std::io::Error::last_os_error()
        ));
    }
    let guard = LinuxSerial(fd);
    unsafe {
        let mut tio: linux_tty::Termios = std::mem::zeroed();
        if linux_tty::tcgetattr(guard.0, &mut tio) == 0 {
            linux_tty::cfmakeraw(&mut tio);
            linux_tty::cfsetspeed(&mut tio, linux_tty::B115200);
            linux_tty::tcsetattr(guard.0, linux_tty::TCSANOW, &tio);
        }
    }
    Ok(guard)
}

#[cfg(target_os = "linux")]
fn write_all_serial(handle: &LinuxSerial, data: &[u8]) -> Result<(), String> {
    let mut off = 0;
    while off < data.len() {
        let mut pfd = linux_tty::PollFd {
            fd: handle.0,
            events: linux_tty::POLLOUT,
            revents: 0,
        };
        let pr = unsafe { linux_tty::poll(&mut pfd, 1, 2000) };
        if pr <= 0 {
            return Err("ORGBRO serial write timed out".to_string());
        }
        let n = unsafe {
            linux_tty::write(
                handle.0,
                data[off..].as_ptr() as *const std::ffi::c_void,
                data.len() - off,
            )
        };
        if n > 0 {
            off += n as usize;
        } else if n < 0 {
            return Err(format!(
                "ORGBRO serial write failed: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_available_serial(handle: &LinuxSerial) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        let mut pfd = linux_tty::PollFd {
            fd: handle.0,
            events: linux_tty::POLLIN,
            revents: 0,
        };
        let pr = unsafe { linux_tty::poll(&mut pfd, 1, 150) };
        if pr <= 0 {
            break;
        }
        let n = unsafe {
            linux_tty::read(
                handle.0,
                buf.as_mut_ptr() as *mut std::ffi::c_void,
                buf.len(),
            )
        };
        if n <= 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
        if out.len() >= 4096 {
            break;
        }
    }
    out
}

/// Parses a `64 F2 ...` device serial reply from ORGBRO `CMD 0x12`.
pub fn parse_orgbro_identity(raw: &[u8]) -> Option<String> {
    let mut i = 0;
    while i + 10 <= raw.len() {
        if raw[i] == 0x64 && raw[i + 1] == 0xF2 {
            let len = (raw[i + 3] as usize) | ((raw[i + 4] as usize) << 8);
            if i + 10 + len <= raw.len() && raw[i + 9 + len] == 0x9B {
                let payload = &raw[i + 5..i + 5 + len];
                let s: String = payload
                    .iter()
                    .copied()
                    .filter(|&b| (0x20..=0x7E).contains(&b))
                    .map(|b| b as char)
                    .collect();
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        i += 1;
    }
    None
}

/// Queries an attached ORGBRO X3 over USB serial without feeding paper.
pub fn query_orgbro_printer(path: &str) -> Result<PrinterStatus, String> {
    let handle = open_serial(path)?;
    thread::sleep(Duration::from_millis(80));
    let _ = read_available_serial(&handle);

    let probe = yk_frame(0x12, 1, &[]);
    write_all_serial(&handle, &probe)?;
    thread::sleep(Duration::from_millis(250));
    let reply = read_available_serial(&handle);

    let serial_id = parse_orgbro_identity(&reply);
    if serial_id.is_none() && !reply.windows(2).any(|w| w == [0x64, 0xFF]) {
        return Err("No ORGBRO YK/Q2 reply on USB serial port".to_string());
    }

    let model = match serial_id {
        Some(ref id) if id.starts_with("X3") => format!("ORGBRO X3 ({id})"),
        Some(id) => format!("ORGBRO ({id})"),
        None => "ORGBRO X3".to_string(),
    };

    // ORGBRO X3: 300 dpi, 864-dot (2.88") head. Default auto label ~2.88" x 2.0" (600 dots tall).
    Ok(PrinterStatus {
        kind: PrinterKind::OrgbroX3,
        path: path.to_string(),
        model,
        firmware: String::new(),
        dpmm: 12,
        dpi: ORGBRO_X3_DPI,
        print_width_dots: ORGBRO_X3_HEAD_DOTS as u32,
        label_length_dots: 640, // ~2.0" printable after auto gap trim
        darkness: "0x0C".to_string(),
        paper_out: false,
        paused: false,
        head_open: false,
        ribbon_out: false,
    })
}

/// Packs a visual monochrome label into 864-dot-wide (108 bytes/row) MSB-first ORGBRO X3 raster rows.
pub fn build_orgbro_raster(layout: &LabelLayout) -> Vec<u8> {
    let vw = layout.visual_w.max(1);
    let vh = layout.visual_h.max(1);
    let visual = render_layout_monochrome(layout, vw, vh);

    let (grid_w, grid_h, grid) = match layout.orientation {
        Orientation::Portrait => (vw as usize, vh as usize, visual),
        Orientation::Landscape => rotate_90_cw(&visual, vw as usize, vh as usize),
    };

    // Center narrower labels across the 864-dot ORGBRO X3 printhead
    let x_pad = ORGBRO_X3_HEAD_DOTS.saturating_sub(grid_w) / 2;
    let copy_w = grid_w.min(ORGBRO_X3_HEAD_DOTS);

    let mut packed = vec![0u8; grid_h * ORGBRO_X3_ROW_BYTES];
    for y in 0..grid_h {
        let src_row = &grid[y * grid_w..(y + 1) * grid_w];
        let dst_row = &mut packed[y * ORGBRO_X3_ROW_BYTES..(y + 1) * ORGBRO_X3_ROW_BYTES];
        for x in 0..copy_w {
            if src_row[x] != 0 {
                let head_x = x_pad + x;
                dst_row[head_x / 8] |= 0x80 >> (head_x % 8);
            }
        }
    }
    packed
}

/// Builds the complete framed YK/Q2 byte stream for printing one label on the ORGBRO X3.
pub fn build_orgbro_print_stream(raster: &[u8], feed_steps: u16) -> Vec<u8> {
    let mut stream = Vec::with_capacity(raster.len() + 512);
    let mut seq: u8 = 15;

    // Verified Snap & Tag / Open-Orgbro X3 setup frames
    stream.extend_from_slice(&yk_frame(0x0A, seq, &[0x78])); // speed
    seq = seq.wrapping_add(1);
    stream.extend_from_slice(&yk_frame(0x09, seq, &[0x0C])); // density
    seq = seq.wrapping_add(1);

    let chunk_bytes = ORGBRO_ROWS_PER_FRAME * ORGBRO_X3_ROW_BYTES; // 432 bytes
    for chunk in raster.chunks(chunk_bytes) {
        stream.extend_from_slice(&yk_frame(0x00, seq, chunk));
        seq = seq.wrapping_add(1);
    }

    stream.extend_from_slice(&yk_frame(0x02, seq, &feed_steps.to_le_bytes()));
    stream
}

/// Prints one or more copies of `layout` directly to an attached ORGBRO X3 over USB serial.
pub fn print_orgbro_label(path: &str, layout: &LabelLayout, copies: u32) -> Result<usize, String> {
    let copies = copies.clamp(1, 99);
    let raster = build_orgbro_raster(layout);
    let stream = build_orgbro_print_stream(&raster, ORGBRO_POST_FEED_STEPS);

    let handle = open_serial(path)?;
    thread::sleep(Duration::from_millis(80));
    let _ = read_available_serial(&handle);

    let mut total_sent = 0usize;
    for copy_idx in 0..copies {
        if copy_idx > 0 {
            thread::sleep(Duration::from_millis(600));
        }
        for chunk in stream.chunks(ORGBRO_WRITE_CHUNK) {
            write_all_serial(&handle, chunk)?;
            total_sent += chunk.len();
            thread::sleep(Duration::from_millis(8));
        }
        // Drain any incoming heartbeat frames without blocking long
        thread::sleep(Duration::from_millis(250));
        let _ = read_available_serial(&handle);
    }

    Ok(total_sent)
}

#[allow(dead_code)]
pub fn bt_addr_to_path(addr: u64) -> String {
    format!("bt://{addr:012X}")
}

#[allow(dead_code)]
pub fn parse_bt_addr(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    let hex_part = trimmed
        .strip_prefix("bt://")
        .or_else(|| trimmed.strip_prefix("BT://"))
        .unwrap_or(trimmed);
    let clean: String = hex_part
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if clean.len() != 12 {
        return None;
    }
    u64::from_str_radix(&clean, 16).ok()
}

#[allow(dead_code)]
pub fn format_bt_mac(addr: u64) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (addr >> 40) & 0xFF,
        (addr >> 32) & 0xFF,
        (addr >> 24) & 0xFF,
        (addr >> 16) & 0xFF,
        (addr >> 8) & 0xFF,
        addr & 0xFF
    )
}

#[cfg(windows)]
fn is_likely_orgbro_bt(name: &str, cod: u32) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    if upper == "X3"
        || upper.starts_with("X3-")
        || upper.starts_with("ORGBRO")
        || upper == "X1"
        || upper.starts_with("X1-")
    {
        return true;
    }
    // Major device class 0x06 (Imaging) + Printer minor bit (0x80)
    let major = (cod >> 8) & 0x1F;
    major == 0x06 && (cod & 0x80) != 0
}

#[cfg(windows)]
pub fn discover_orgbro_bluetooth(cached_mac: Option<&str>) -> Vec<u64> {
    let mut addrs = Vec::new();
    if let Some(m) = cached_mac.and_then(parse_bt_addr) {
        addrs.push(m);
    }

    unsafe {
        let sp = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as DWORD,
            fReturnAuthenticated: 1,
            fReturnRemembered: 1,
            fReturnUnknown: 1,
            fReturnConnected: 1,
            fIssueInquiry: 1,
            cTimeoutMultiplier: 2,
            hRadio: ptr::null_mut(),
        };
        let mut di: BLUETOOTH_DEVICE_INFO = mem::zeroed();
        di.dwSize = mem::size_of::<BLUETOOTH_DEVICE_INFO>() as DWORD;
        let h = BluetoothFindFirstDevice(&sp, &mut di);
        if !h.is_null() {
            loop {
                let name = from_wide_slice(&di.szName);
                if is_likely_orgbro_bt(&name, di.ulClassofDevice) && !addrs.contains(&di.Address) {
                    addrs.push(di.Address);
                }
                if BluetoothFindNextDevice(h, &mut di) == 0 {
                    break;
                }
            }
            BluetoothFindDeviceClose(h);
        }
    }
    addrs
}

#[cfg(windows)]
struct BtSocket(usize);

#[cfg(windows)]
impl Drop for BtSocket {
    fn drop(&mut self) {
        if self.0 != INVALID_SOCKET {
            unsafe {
                closesocket(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn open_bt_rfcomm(addr: u64, rcv_timeout_ms: i32) -> Result<BtSocket, String> {
    use std::sync::OnceLock;
    static WSA_INIT: OnceLock<i32> = OnceLock::new();
    let wsa_rc = *WSA_INIT.get_or_init(|| unsafe {
        let mut data: WSADATA = mem::zeroed();
        WSAStartup(0x0202, &mut data)
    });
    if wsa_rc != 0 {
        return Err(format!("WinSock init failed ({wsa_rc})"));
    }

    let sock = unsafe { socket(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM) };
    if sock == INVALID_SOCKET {
        let err = unsafe { WSAGetLastError() };
        return Err(format!("Bluetooth socket failed (WSA {err})"));
    }
    let guard = BtSocket(sock);

    unsafe {
        let snd_ms: i32 = 3000;
        setsockopt(
            guard.0,
            SOL_SOCKET,
            SO_RCVTIMEO,
            &rcv_timeout_ms as *const i32 as *const i8,
            4,
        );
        setsockopt(
            guard.0,
            SOL_SOCKET,
            SO_SNDTIMEO,
            &snd_ms as *const i32 as *const i8,
            4,
        );
    }

    let sa = SOCKADDR_BTH {
        addressFamily: AF_BTH as WORD,
        btAddr: addr,
        serviceClassId: IID_NULL,
        port: 1, // Verified ORGBRO X3 RFCOMM SPP channel 1
    };
    let rc = unsafe {
        connect(
            guard.0,
            &sa as *const SOCKADDR_BTH as *const c_void,
            mem::size_of::<SOCKADDR_BTH>() as i32,
        )
    };
    if rc != 0 {
        let err = unsafe { WSAGetLastError() };
        return Err(format!(
            "Could not connect to ORGBRO Bluetooth {} (WSA {err})",
            format_bt_mac(addr)
        ));
    }
    Ok(guard)
}

#[cfg(windows)]
fn bt_send_all(sock: &BtSocket, data: &[u8]) -> Result<(), String> {
    let mut off = 0;
    while off < data.len() {
        let n = unsafe {
            send(
                sock.0,
                data[off..].as_ptr() as *const i8,
                (data.len() - off) as i32,
                0,
            )
        };
        if n <= 0 {
            let err = unsafe { WSAGetLastError() };
            return Err(format!("Bluetooth send failed (WSA {err})"));
        }
        off += n as usize;
    }
    Ok(())
}

#[cfg(windows)]
fn bt_recv_some(sock: &BtSocket) -> Vec<u8> {
    let mut buf = [0u8; 1024];
    let n = unsafe { recv(sock.0, buf.as_mut_ptr() as *mut i8, buf.len() as i32, 0) };
    if n > 0 {
        buf[..n as usize].to_vec()
    } else {
        Vec::new()
    }
}

#[cfg(windows)]
pub fn query_orgbro_bluetooth(addr: u64) -> Result<PrinterStatus, String> {
    let sock = open_bt_rfcomm(addr, 1500)?;
    let probe = yk_frame(0x12, 1, &[]);
    bt_send_all(&sock, &probe)?;
    let reply = bt_recv_some(&sock);

    let serial_id = parse_orgbro_identity(&reply);
    if serial_id.is_none() && !reply.windows(2).any(|w| w == [0x64, 0xFF]) {
        return Err("Bluetooth device did not answer ORGBRO identity query".to_string());
    }

    let model = match serial_id {
        Some(ref id) if id.starts_with("X3") => format!("ORGBRO X3 ({id})"),
        Some(id) => format!("ORGBRO ({id})"),
        None => "ORGBRO X3".to_string(),
    };

    Ok(PrinterStatus {
        kind: PrinterKind::OrgbroX3Bluetooth,
        path: bt_addr_to_path(addr),
        model,
        firmware: String::new(),
        dpmm: 12,
        dpi: ORGBRO_X3_DPI,
        print_width_dots: ORGBRO_X3_HEAD_DOTS as u32,
        label_length_dots: 640,
        darkness: "0x0C".to_string(),
        paper_out: false,
        paused: false,
        head_open: false,
        ribbon_out: false,
    })
}

#[cfg(windows)]
pub fn print_orgbro_bluetooth(
    path: &str,
    layout: &LabelLayout,
    copies: u32,
) -> Result<usize, String> {
    let addr = parse_bt_addr(path).ok_or_else(|| "Invalid Bluetooth printer address".to_string())?;
    let copies = copies.clamp(1, 99);
    let raster = build_orgbro_raster(layout);
    let stream = build_orgbro_print_stream(&raster, ORGBRO_POST_FEED_STEPS);

    let sock = open_bt_rfcomm(addr, 120)?;
    let mut total_sent = 0usize;
    for copy_idx in 0..copies {
        if copy_idx > 0 {
            thread::sleep(Duration::from_millis(800));
        }
        for chunk in stream.chunks(ORGBRO_WRITE_CHUNK) {
            bt_send_all(&sock, chunk)?;
            total_sent += chunk.len();
            thread::sleep(Duration::from_millis(20));
        }
        // Give the printer time to finish feeding and drain status replies before closing
        thread::sleep(Duration::from_millis(900));
        let _ = bt_recv_some(&sock);
    }
    Ok(total_sent)
}

#[cfg(target_os = "linux")]
pub fn discover_orgbro_bluetooth(_cached_mac: Option<&str>) -> Vec<u64> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub fn query_orgbro_bluetooth(_addr: u64) -> Result<PrinterStatus, String> {
    Err("Bluetooth discovery is currently supported on Windows".to_string())
}

#[cfg(target_os = "linux")]
pub fn print_orgbro_bluetooth(
    _path: &str,
    _layout: &LabelLayout,
    _copies: u32,
) -> Result<usize, String> {
    Err("Bluetooth printing is currently supported on Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_yk_frame_with_6bit_seq() {
        let f = yk_frame(0x02, 0x45, &[0xA0, 0x00]);
        assert_eq!(f, vec![0x64, 0x02, 0x05, 0x02, 0x00, 0xA0, 0x00, 0, 0, 0, 0, 0x9B]);
    }

    #[test]
    fn parses_real_orgbro_x3_cmd12_reply() {
        let raw: Vec<u8> = vec![
            0x64, 0xF2, 0x66, 0x10, 0x00, 0x58, 0x33, 0x2D, 0x57, 0x42, 0x55, 0x32, 0x35, 0x30,
            0x31, 0x32, 0x30, 0x34, 0x34, 0x39, 0x30, 0x80, 0x5C, 0x34, 0x12, 0x9B,
        ];
        assert_eq!(
            parse_orgbro_identity(&raw),
            Some("X3-WBU2501204490".to_string())
        );
    }

    #[test]
    fn builds_432_byte_raster_frames_and_feed() {
        let raster = vec![0xFFu8; ORGBRO_X3_ROW_BYTES * 6]; // 6 rows -> 432 + 216
        let stream = build_orgbro_print_stream(&raster, 160);
        // speed(11) + density(11) + frame1(442) + frame2(226) + feed(12)
        assert_eq!(stream.len(), 11 + 11 + 442 + 226 + 12);
        assert_eq!(stream[0], 0x64);
        assert_eq!(stream[1], 0x0A);
        assert_eq!(*stream.last().unwrap(), 0x9B);
    }

    #[test]
    fn parses_bt_mac_formats() {
        assert_eq!(parse_bt_addr("bt://050600006256"), Some(0x0506_0000_6256));
        assert_eq!(parse_bt_addr("05:06:00:00:62:56"), Some(0x0506_0000_6256));
        assert_eq!(bt_addr_to_path(0x0506_0000_6256), "bt://050600006256");
        assert_eq!(format_bt_mac(0x0506_0000_6256), "05:06:00:00:62:56");
    }

    #[test]
    #[ignore]
    fn live_usb_probe_real_orgbro() {
        let devs = discover_orgbro_printers();
        assert!(!devs.is_empty(), "expected attached ORGBRO X3 USB serial device");
        let status = query_orgbro_printer(&devs[0].path).expect("query_orgbro_printer failed");
        assert!(status.model.contains("X3"), "unexpected model: {:?}", status);
        assert_eq!(status.dpi, 300);
        assert_eq!(status.print_width_dots, 864);
    }

    #[test]
    #[ignore]
    fn live_bluetooth_probe_real_orgbro() {
        let addrs = discover_orgbro_bluetooth(None);
        assert!(!addrs.is_empty(), "expected nearby ORGBRO X3 Bluetooth printer");
        let status = query_orgbro_bluetooth(addrs[0]).expect("query_orgbro_bluetooth failed");
        assert!(status.model.contains("X3"), "unexpected model: {:?}", status);
        assert_eq!(status.kind, PrinterKind::OrgbroX3Bluetooth);
        assert_eq!(status.dpi, 300);
    }
}
