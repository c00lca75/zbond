//! Per-OS pieces: the default data directory and owner-only protection of secret files (FE-1 §9).
//!
//! - Unix (Linux, macOS): the home directory is `0700`, secret files are created `0600` (no window with wider bits).
//! - Windows: a **protected** DACL with a single ACE, "full access for the current user's SID". Inherited ACEs (Users,
//!   Administrators, SYSTEM, ...) are removed; on the directory the ACE is inherited by new files and subdirectories.
//!   Administrators can still take ownership or read with backup privilege, as root can on Unix.
//!
//! Default data directory (`--home`/`--relay` override it): Linux `$XDG_DATA_HOME/zbond` or `~/.local/share/zbond`,
//! macOS `~/Library/Application Support/zbond`, Windows `%LOCALAPPDATA%\zbond` (per user, not roaming).

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::R;

/// `<platform data dir>/zbond`, or `None` if the environment gives no absolute base directory.
pub fn default_data_dir() -> Option<PathBuf> {
    data_dir_from(|k| std::env::var_os(k))
}

/// Same as [`default_data_dir`], with the environment passed in (testable). Relative values are ignored.
pub fn data_dir_from(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let abs = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
    #[cfg(windows)]
    let base =
        abs("LOCALAPPDATA").or_else(|| abs("USERPROFILE").map(|h| h.join("AppData").join("Local")));
    #[cfg(target_os = "macos")]
    let base = abs("HOME").map(|h| h.join("Library").join("Application Support"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = abs("XDG_DATA_HOME").or_else(|| abs("HOME").map(|h| h.join(".local").join("share")));
    #[cfg(not(any(unix, windows)))]
    let base: Option<PathBuf> = {
        let _ = abs;
        None
    };
    base.map(|b| b.join("zbond"))
}

/// Creates `dir` (and parents) and restricts it to the current user. Fails if the restriction cannot be applied.
pub fn ensure_private_dir(dir: &Path) -> R<()> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    restrict(dir, true).map_err(|e| format!("cannot restrict {} to the owner: {e}", dir.display()))
}

/// Restricts an existing file to the current user (Unix `0600`, Windows owner-only DACL).
pub fn restrict_file(path: &Path) -> R<()> {
    restrict(path, false)
        .map_err(|e| format!("cannot restrict {} to the owner: {e}", path.display()))
}

/// Atomic write of a secret: the temporary file is owner-only **before** the data is written, then fsync and rename.
pub fn write_secret(path: &Path, data: &[u8]) -> R<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    {
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp).map_err(|e| e.to_string())?;
        restrict_file(&tmp)?;
        f.write_all(data).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// True if only the current user has access: Unix — no group/other bits; Windows — protected DACL whose only ACE
/// is an allow ACE for the current user's SID. Used by tests and by `zbondd` to warn about a loose home.
pub fn is_private(path: &Path) -> R<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = fs::metadata(path)
            .map_err(|e| e.to_string())?
            .permissions()
            .mode();
        Ok(m & 0o077 == 0)
    }
    #[cfg(windows)]
    {
        win::is_owner_only(path).map_err(|e| e.to_string())
    }
    // Web build (D-88, `55` §2.2): the home is the page origin's own storage inside the Worker (no other OS account
    // or site reaches it), kept encrypted at rest by the web runtime; "owner-only" holds by construction.
    #[cfg(target_os = "wasi")]
    {
        let _ = path;
        Ok(true)
    }
    #[cfg(not(any(unix, windows, target_os = "wasi")))]
    {
        let _ = path;
        Ok(false)
    }
}

#[cfg(unix)]
fn restrict(path: &Path, dir: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(
        path,
        fs::Permissions::from_mode(if dir { 0o700 } else { 0o600 }),
    )
}

#[cfg(windows)]
fn restrict(path: &Path, dir: bool) -> std::io::Result<()> {
    win::set_owner_only(path, dir)
}

/// Web build (D-88, `55` §2.2): files live in the page origin's own storage inside the Worker, which no other
/// account or site reaches, and the whole home is encrypted at rest by the web runtime: owner-only by construction.
#[cfg(target_os = "wasi")]
fn restrict(_: &Path, _: bool) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(any(unix, windows, target_os = "wasi")))]
fn restrict(_: &Path, _: bool) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "no owner-only file protection on this platform",
    ))
}

#[cfg(windows)]
mod win {
    //! Owner-only DACL through the Win32 security API (advapi32).
    use std::io::{Error, Result};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        GetNamedSecurityInfoW, SetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        AddAccessAllowedAceEx, EqualSid, GetAce, GetLengthSid, GetSecurityDescriptorControl,
        GetTokenInformation, InitializeAcl, TokenUser, ACCESS_ALLOWED_ACE, ACL, ACL_REVISION,
        CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
        TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// The current process user's `TOKEN_USER` (the SID points into the returned buffer).
    struct UserSid(Vec<u64>);

    impl UserSid {
        fn current() -> Result<UserSid> {
            unsafe {
                let mut tok: HANDLE = null_mut();
                if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
                    return Err(Error::last_os_error());
                }
                let mut len = 0u32;
                GetTokenInformation(tok, TokenUser, null_mut(), 0, &mut len);
                // u64 storage keeps TOKEN_USER (pointer + u32) aligned.
                let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
                let ok =
                    GetTokenInformation(tok, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
                let err = Error::last_os_error();
                CloseHandle(tok);
                if ok == 0 {
                    return Err(err);
                }
                Ok(UserSid(buf))
            }
        }

        fn sid(&self) -> PSID {
            unsafe { (*(self.0.as_ptr() as *const TOKEN_USER)).User.Sid }
        }
    }

    pub fn set_owner_only(path: &Path, dir: bool) -> Result<()> {
        let user = UserSid::current()?;
        unsafe {
            let sid = user.sid();
            let size = std::mem::size_of::<ACL>()
                + std::mem::size_of::<ACCESS_ALLOWED_ACE>()
                + GetLengthSid(sid) as usize;
            let mut acl = vec![0u64; size.div_ceil(8)];
            let pacl = acl.as_mut_ptr() as *mut ACL;
            if InitializeAcl(pacl, (acl.len() * 8) as u32, ACL_REVISION) == 0 {
                return Err(Error::last_os_error());
            }
            let flags = if dir {
                OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
            } else {
                0
            };
            if AddAccessAllowedAceEx(pacl, ACL_REVISION, flags, FILE_ALL_ACCESS, sid) == 0 {
                return Err(Error::last_os_error());
            }
            let w = wide(path);
            let rc = SetNamedSecurityInfoW(
                w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                pacl,
                null_mut(),
            );
            if rc != ERROR_SUCCESS {
                return Err(Error::from_raw_os_error(rc as i32));
            }
        }
        Ok(())
    }

    pub fn is_owner_only(path: &Path) -> Result<bool> {
        let user = UserSid::current()?;
        unsafe {
            let w = wide(path);
            let mut dacl: *mut ACL = null_mut();
            let mut sd: PSECURITY_DESCRIPTOR = null_mut();
            let rc = GetNamedSecurityInfoW(
                w.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            );
            if rc != ERROR_SUCCESS {
                return Err(Error::from_raw_os_error(rc as i32));
            }
            let mut ok = false;
            let (mut control, mut rev) = (0u16, 0u32);
            // A null DACL means "everyone has full access".
            if !dacl.is_null()
                && GetSecurityDescriptorControl(sd, &mut control, &mut rev) != 0
                && control & SE_DACL_PROTECTED != 0
                && (*dacl).AceCount == 1
            {
                let mut ace: *mut core::ffi::c_void = null_mut();
                if GetAce(dacl, 0, &mut ace) != 0 {
                    let a = ace as *const ACCESS_ALLOWED_ACE;
                    let ace_sid = std::ptr::addr_of!((*a).SidStart) as PSID;
                    ok = (*a).Header.AceType == ACCESS_ALLOWED_ACE_TYPE
                        && EqualSid(ace_sid, user.sid()) != 0;
                }
            }
            LocalFree(sd);
            Ok(ok)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("zbond-chat-platform-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn private_dir_and_secret_file_are_owner_only() {
        let d = tmp("priv");
        ensure_private_dir(&d.join("home")).unwrap();
        assert!(is_private(&d.join("home")).unwrap());
        let f = d.join("home").join("sub").join("secret");
        write_secret(&f, b"k").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"k");
        assert!(is_private(&f).unwrap());
        // overwrite keeps it private, no temporary file left behind
        write_secret(&f, b"k2").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"k2");
        assert!(is_private(&f).unwrap());
        assert!(!f.with_extension("tmp").exists());
        // a plain file in a fresh directory is not private until restricted (Unix umask; Windows inherited ACEs)
        let loose_dir = d.join("loose");
        fs::create_dir_all(&loose_dir).unwrap();
        let loose = loose_dir.join("f");
        fs::write(&loose, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(!is_private(&loose).unwrap());
        restrict_file(&loose).unwrap();
        assert!(is_private(&loose).unwrap());
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn unix_modes_are_exact() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("modes");
        ensure_private_dir(&d).unwrap();
        assert_eq!(
            fs::metadata(&d).unwrap().permissions().mode() & 0o777,
            0o700
        );
        write_secret(&d.join("s"), b"x").unwrap();
        assert_eq!(
            fs::metadata(d.join("s")).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn windows_children_inherit_owner_only_acl() {
        // the private home carries the protected owner-only DACL; a secret written in it is protected itself,
        // and a plain file created there is not protected (inherited ACE only) until restricted.
        let d = tmp("inherit");
        ensure_private_dir(&d).unwrap();
        assert!(is_private(&d).unwrap());
        write_secret(&d.join("seed"), b"x").unwrap();
        assert!(is_private(&d.join("seed")).unwrap());
        fs::write(d.join("plain"), b"x").unwrap();
        assert!(!is_private(&d.join("plain")).unwrap());
        restrict_file(&d.join("plain")).unwrap();
        assert!(is_private(&d.join("plain")).unwrap());
        let _ = fs::remove_dir_all(&d);
    }

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn data_dir_linux() {
        assert_eq!(
            data_dir_from(env(&[("HOME", "/home/a")])),
            Some(PathBuf::from("/home/a/.local/share/zbond"))
        );
        assert_eq!(
            data_dir_from(env(&[("HOME", "/home/a"), ("XDG_DATA_HOME", "/data")])),
            Some(PathBuf::from("/data/zbond"))
        );
        // relative XDG_DATA_HOME is invalid per the XDG spec and ignored
        assert_eq!(
            data_dir_from(env(&[("HOME", "/home/a"), ("XDG_DATA_HOME", "rel")])),
            Some(PathBuf::from("/home/a/.local/share/zbond"))
        );
        assert_eq!(data_dir_from(env(&[("HOME", "rel")])), None);
        assert_eq!(data_dir_from(env(&[])), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn data_dir_macos() {
        assert_eq!(
            data_dir_from(env(&[("HOME", "/Users/a"), ("XDG_DATA_HOME", "/data")])),
            Some(PathBuf::from("/Users/a/Library/Application Support/zbond"))
        );
        assert_eq!(data_dir_from(env(&[])), None);
    }

    #[cfg(windows)]
    #[test]
    fn data_dir_windows() {
        assert_eq!(
            data_dir_from(env(&[
                ("LOCALAPPDATA", r"C:\Users\a\AppData\Local"),
                ("APPDATA", r"C:\Users\a\AppData\Roaming")
            ])),
            Some(PathBuf::from(r"C:\Users\a\AppData\Local\zbond"))
        );
        assert_eq!(
            data_dir_from(env(&[("USERPROFILE", r"C:\Users\a")])),
            Some(PathBuf::from(r"C:\Users\a\AppData\Local\zbond"))
        );
        assert_eq!(data_dir_from(env(&[("LOCALAPPDATA", r"rel\dir")])), None);
    }
}
