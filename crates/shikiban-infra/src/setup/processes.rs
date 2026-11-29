pub struct ProcessEntry {
    pub name: String,
    pub parent_pid: u32,
}

pub(super) fn background_installer(
    entries: &[ProcessEntry],
    own_pid: u32,
) -> Option<&ProcessEntry> {
    entries.iter().find(|entry| {
        [
            "vs_installer.exe",
            "vs_installershell.exe",
            "vs_setup_bootstrapper.exe",
            "vs_buildtools.exe",
            "rustup-init.exe",
        ]
        .iter()
        .any(|name| entry.name.eq_ignore_ascii_case(name))
            || (entry.parent_pid != own_pid && entry.name.eq_ignore_ascii_case("winget.exe"))
    })
}

#[cfg(windows)]
pub(super) fn list_processes() -> Option<Vec<ProcessEntry>> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    // The snapshot handle is closed after enumeration, including on API errors.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut entries = Vec::new();
        let mut has_entry = Process32FirstW(snapshot, &mut entry);
        while has_entry != 0 {
            let length = entry
                .szExeFile
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(entry.szExeFile.len());
            entries.push(ProcessEntry {
                name: String::from_utf16_lossy(&entry.szExeFile[..length]),
                parent_pid: entry.th32ParentProcessID,
            });
            has_entry = Process32NextW(snapshot, &mut entry);
        }
        let complete = GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snapshot);
        complete.then_some(entries)
    }
}

#[cfg(not(windows))]
pub(super) fn list_processes() -> Option<Vec<ProcessEntry>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_installer_names_case_insensitively_and_ignores_own_winget() {
        let own_pid = 10;
        for name in [
            "VS_INSTALLER.EXE",
            "vs_installershell.exe",
            "vs_setup_bootstrapper.exe",
            "vs_buildtools.exe",
            "RUSTUP-INIT.EXE",
            "WiNgEt.ExE",
        ] {
            let entries = [
                ProcessEntry {
                    name: "winget.exe".into(),
                    parent_pid: own_pid,
                },
                ProcessEntry {
                    name: "rustup.exe".into(),
                    parent_pid: 11,
                },
                ProcessEntry {
                    name: name.into(),
                    parent_pid: 11,
                },
            ];
            assert!(background_installer(&entries[..2], own_pid).is_none());
            assert_eq!(background_installer(&entries, own_pid).unwrap().name, name);
        }
    }
}
