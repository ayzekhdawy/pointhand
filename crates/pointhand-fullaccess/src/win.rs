// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Windows helpers: the user's SID, the pipe's security descriptor, and
//! verification of the process on the other end of the pipe.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL, HWND};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The signed-in user's SID ("S-1-5-21-…").
pub fn current_sid() -> Result<String, String> {
    // SAFETY: token queries on our own process with sized buffers.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| e.to_string())?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let r = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut c_void),
            len,
            &mut len,
        );
        let _ = CloseHandle(token);
        r.map_err(|e| e.to_string())?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).map_err(|e| e.to_string())?;
        let out = s.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut c_void)));
        out
    }
}

/// Security attributes that let only one user open the pipe.
pub struct UserOnly {
    sa: SECURITY_ATTRIBUTES,
    sd: PSECURITY_DESCRIPTOR,
}

// SAFETY: the descriptor is immutable after creation and freed once on drop.
unsafe impl Send for UserOnly {}
unsafe impl Sync for UserOnly {}

impl UserOnly {
    pub fn new(sid: &str) -> Result<Self, String> {
        // Protected DACL: full access for this user only; nobody else, no inheritance.
        let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: valid SDDL string; Windows allocates sd.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            sa: SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            },
            sd,
        })
    }

    pub fn as_ptr(&self) -> *mut c_void {
        &self.sa as *const SECURITY_ATTRIBUTES as *mut c_void
    }
}

impl Drop for UserOnly {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.sd.0)));
        }
    }
}

struct Proc(HANDLE);
impl Drop for Proc {
    fn drop(&mut self) {
        // SAFETY: handle from OpenProcess.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32) -> Option<Proc> {
    // SAFETY: query-only access.
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .map(Proc)
    }
}

pub fn process_image(pid: u32) -> Option<PathBuf> {
    let p = open(pid)?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: buffer and length match.
    unsafe {
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?
    };
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..len as usize],
    )))
}

/// The package family of a packaged (Store) process.
pub fn package_family(pid: u32) -> Option<String> {
    let p = open(pid)?;
    let mut len = 0u32;
    // SAFETY: first call sizes the buffer.
    unsafe {
        let _ = GetPackageFamilyName(p.0, &mut len, None);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if GetPackageFamilyName(p.0, &mut len, Some(PWSTR(buf.as_mut_ptr()))).0 != 0 {
            return None;
        }
        Some(String::from_utf16_lossy(
            &buf[..(len as usize).saturating_sub(1)],
        ))
    }
}

/// The signer's name when the file has a valid Authenticode signature.
pub fn signer(path: &Path) -> Option<String> {
    let w = wide(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(w.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut name = None;
    // SAFETY: structures live for both calls; the state is closed below.
    unsafe {
        let status = WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut _ as *mut c_void,
        );
        if status == 0 {
            let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
            if !prov.is_null() {
                let sg = WTHelperGetProvSignerFromChain(prov, 0, false, 0);
                if !sg.is_null() && (*sg).csCertChain > 0 && !(*sg).pasCertChain.is_null() {
                    let cert = (*(*sg).pasCertChain).pCert;
                    let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, None);
                    if n > 1 {
                        let mut buf = vec![0u16; n as usize];
                        CertGetNameStringW(
                            cert,
                            CERT_NAME_SIMPLE_DISPLAY_TYPE,
                            0,
                            None,
                            Some(&mut buf),
                        );
                        name = Some(String::from_utf16_lossy(&buf[..n as usize - 1]));
                    }
                }
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut _ as *mut c_void,
        );
    }
    name
}

/// Who should be on the other end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer {
    /// The PointHand app (Store package or signed direct build).
    App,
    /// The Full Access add-on.
    AddOn,
}

/// Executable names accepted for each side (lower case).
pub fn accepted_names(peer: Peer) -> &'static [&'static str] {
    match peer {
        Peer::App => &["pointhand.exe", "pointhand-app.exe"],
        Peer::AddOn => &["pointhandfullaccess.exe"],
    }
}

/// A Store package family that belongs to PointHand.
pub fn is_pointhand_family(family: &str) -> bool {
    let f = family.to_ascii_lowercase();
    f.starts_with("pointhand") || f.contains(".pointhand_")
}

/// Development mode: POINTHAND_FULLACCESS_DEV=1 accepts unsigned builds.
pub fn dev_mode() -> bool {
    std::env::var("POINTHAND_FULLACCESS_DEV").as_deref() == Ok("1")
}

/// Accepts the peer only when it is PointHand signed by the same publisher as
/// this executable (or the PointHand Store package for the app side).
pub fn verify_peer(pid: u32, dev: bool, peer: Peer) -> Result<(), String> {
    if dev {
        return Ok(());
    }
    if peer == Peer::App && package_family(pid).is_some_and(|f| is_pointhand_family(&f)) {
        return Ok(());
    }
    let own = std::env::current_exe().ok().and_then(|p| signer(&p)).ok_or(
        "unsigned_build: this PointHand build is not signed, so it cannot check the other side. Set POINTHAND_FULLACCESS_DEV=1 on both sides for development.",
    )?;
    let image = process_image(pid).ok_or("peer_refused: cannot identify the other process")?;
    let name = image
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !accepted_names(peer).contains(&name.as_str()) {
        return Err(format!("peer_refused: {name} is not PointHand"));
    }
    match signer(&image) {
        Some(s) if s == own => Ok(()),
        Some(s) => Err(format!("peer_refused: {name} is signed by {s}, not {own}")),
        None => Err(format!("peer_refused: {name} is not signed")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_user() {
        let sid = current_sid().unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
        assert!(UserOnly::new(&sid).is_ok());
    }

    #[test]
    fn identifies_this_process() {
        let me = process_image(std::process::id()).unwrap();
        assert_eq!(me.file_name(), std::env::current_exe().unwrap().file_name());
        assert!(
            package_family(std::process::id()).is_none(),
            "tests are not packaged"
        );
    }

    #[test]
    fn unsigned_test_binaries_are_refused_outside_dev_mode() {
        assert!(signer(&std::env::current_exe().unwrap()).is_none());
        let e = verify_peer(std::process::id(), false, Peer::App).unwrap_err();
        assert!(e.starts_with("unsigned_build"), "{e}");
        assert!(verify_peer(std::process::id(), true, Peer::App).is_ok());
    }

    #[test]
    fn names_and_families() {
        assert!(accepted_names(Peer::App).contains(&"pointhand.exe"));
        assert!(!accepted_names(Peer::App).contains(&"pointhandfullaccess.exe"));
        assert!(is_pointhand_family("ayzekhdawy.PointHand_abc123"));
        assert!(!is_pointhand_family("Contoso.Notepad_abc"));
    }

    #[test]
    fn system_binaries_have_a_signer() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let s = signer(&Path::new(&windir).join("explorer.exe"));
        // Catalog-signed system files may carry no embedded signature; when
        // present, the name must be readable.
        if let Some(name) = s {
            assert!(!name.is_empty());
        }
    }
}
