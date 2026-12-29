use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ActiveWindowInfo {
    pub pid: u32,
    pub process_name: String,
    pub process_path: String,
    pub window_title: String,
}

#[cfg(windows)]
mod platform {
    use super::ActiveWindowInfo;
    use std::path::Path;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    };

    struct HandleGuard(HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    pub fn get_active_window_info() -> Result<ActiveWindowInfo, String> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return Err("Aktif ön plan penceresi bulunamadı".to_string());
            }

            let title_len = GetWindowTextLengthW(hwnd);
            let window_title = if title_len > 0 {
                let mut buf = vec![0u16; (title_len as usize) + 1];
                let copied = GetWindowTextW(hwnd, &mut buf);
                String::from_utf16_lossy(&buf[..copied as usize])
            } else {
                String::new()
            };

            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return Err("Pencereye ait süreç kimliği (PID) alınamadı".to_string());
            }

            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                .map_err(|e| format!("OpenProcess hatası (PID {pid}): {e}"))?;
            let _guard = HandleGuard(handle);

            let mut path_buf = vec![0u16; 1024];
            let mut size = path_buf.len() as u32;
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_FORMAT(0),
                PWSTR(path_buf.as_mut_ptr()),
                &mut size,
            )
            .map_err(|e| format!("QueryFullProcessImageNameW hatası (PID {pid}): {e}"))?;

            let process_path = String::from_utf16_lossy(&path_buf[..size as usize]);
            let process_name = Path::new(&process_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown.exe")
                .to_string();

            Ok(ActiveWindowInfo {
                pid,
                process_name,
                process_path,
                window_title,
            })
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::ActiveWindowInfo;

    pub fn get_active_window_info() -> Result<ActiveWindowInfo, String> {
        Err("win_capture yalnızca Windows üzerinde desteklenir".to_string())
    }
}

/// Şu anda odakta (foreground) olan pencerenin başlığını ve çalıştırılabilir `.exe` adını döndürür.
pub fn get_active_window_info() -> Result<ActiveWindowInfo, String> {
    platform::get_active_window_info()
}
