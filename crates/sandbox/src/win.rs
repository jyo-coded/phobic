//! Windows implementation. Three processes are involved in running one command:
//!
//! ```text
//! app ──spawns──► agent-sandbox launch   (you)      kill-on-close job, logs the sandbox account on
//!                     └──► agent-sandbox run   (sandbox account)   private desktop, write-restricted token
//!                              └──► the command  (sandbox account, restricted token, private desktop)
//! ```

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::NetManagement::*;
use windows_sys::Win32::Security::Authentication::Identity::*;
use windows_sys::Win32::Security::Authorization::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;

use crate::{LaunchRequest, Probe, RunRequest, SetupRequest, SetupResult, ACCOUNT_LOCAL, ACCOUNT_STRICT, GROUP};

type Res<T> = Result<T, String>;

const RULE_INTERNET: &str = "AgentSandbox-Block-Internet";
const RULE_GROUP: &str = "Local Coding Agent sandbox";
const USER_LIST_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\SpecialAccounts\UserList";
const GENERIC_ALL_: u32 = 0x1000_0000;

// ------------------------------------------------------------------ small helpers

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

fn win_err(what: &str, code: u32) -> String {
    format!("{what}: {} (Windows error {code})", std::io::Error::from_raw_os_error(code as i32).to_string().trim_end_matches(&format!(" (os error {code})")))
}

fn last(what: &str) -> String {
    win_err(what, unsafe { GetLastError() })
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// A SID parsed from its string form.
struct Sid(PSID);
impl Sid {
    fn parse(s: &str) -> Res<Sid> {
        let mut p: PSID = null_mut();
        if unsafe { ConvertStringSidToSidW(wide(s).as_ptr(), &mut p) } == 0 {
            return Err(last(&format!("invalid SID {s}")));
        }
        Ok(Sid(p))
    }
}
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0 as _) };
    }
}

/// A security descriptor built from SDDL.
struct Descriptor(PSECURITY_DESCRIPTOR);
impl Descriptor {
    fn parse(sddl: &str) -> Res<Descriptor> {
        let mut p: PSECURITY_DESCRIPTOR = null_mut();
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(sddl).as_ptr(), SDDL_REVISION_1, &mut p, null_mut()) } == 0 {
            return Err(last("invalid access list"));
        }
        Ok(Descriptor(p))
    }
    fn attributes(&self, inherit: bool) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0, bInheritHandle: inherit as i32 }
    }
}
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0 as _) };
    }
}

fn sid_string(sid: PSID) -> Res<String> {
    let mut p: *mut u16 = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut p) } == 0 {
        return Err(last("cannot read a SID"));
    }
    let s = from_wide(p);
    unsafe { LocalFree(p as _) };
    Ok(s)
}

fn token_info(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Res<Vec<u64>> {
    unsafe {
        let mut len = 0u32;
        GetTokenInformation(token, class, null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)]; // u64 for alignment
        if GetTokenInformation(token, class, buf.as_mut_ptr() as *mut c_void, len, &mut len) == 0 {
            return Err(last("cannot read token information"));
        }
        Ok(buf)
    }
}

fn token_user(token: HANDLE) -> Res<String> {
    let buf = token_info(token, TokenUser)?;
    sid_string(unsafe { (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid })
}

fn token_logon_sid(token: HANDLE) -> Option<String> {
    const SE_GROUP_LOGON_ID: u32 = 0xC000_0000;
    let buf = token_info(token, TokenGroups).ok()?;
    unsafe {
        let groups = &*(buf.as_ptr() as *const TOKEN_GROUPS);
        let list = std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize);
        list.iter().find(|g| g.Attributes & SE_GROUP_LOGON_ID == SE_GROUP_LOGON_ID).and_then(|g| sid_string(g.Sid).ok())
    }
}

fn own_token(access: TOKEN_ACCESS_MASK) -> Res<Handle> {
    let mut t: HANDLE = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut t) } == 0 {
        return Err(last("cannot open the process token"));
    }
    Ok(Handle(t))
}

/// SID of the user running this process.
pub fn current_user_sid() -> Res<String> {
    token_user(own_token(TOKEN_QUERY)?.0)
}

/// SID of a local account, if it exists.
pub fn account_sid(name: &str) -> Option<String> {
    unsafe {
        let (mut cb, mut cch, mut kind) = (0u32, 0u32, 0i32);
        let n = wide(name);
        LookupAccountNameW(null(), n.as_ptr(), null_mut(), &mut cb, null_mut(), &mut cch, &mut kind);
        if cb == 0 {
            return None;
        }
        let mut sid = vec![0u64; (cb as usize).div_ceil(8)];
        let mut dom = vec![0u16; cch as usize + 1];
        if LookupAccountNameW(null(), n.as_ptr(), sid.as_mut_ptr() as PSID, &mut cb, dom.as_mut_ptr(), &mut cch, &mut kind) == 0 {
            return None;
        }
        sid_string(sid.as_mut_ptr() as PSID).ok()
    }
}

/// Localized account or group name for a well-known SID (e.g. the Users group).
fn name_of_sid(sid: &str) -> Res<String> {
    let sid = Sid::parse(sid)?;
    unsafe {
        let (mut a, mut b, mut kind) = (256u32, 256u32, 0i32);
        let (mut name, mut dom) = (vec![0u16; 256], vec![0u16; 256]);
        if LookupAccountSidW(null(), sid.0, name.as_mut_ptr(), &mut a, dom.as_mut_ptr(), &mut b, &mut kind) == 0 {
            return Err(last("cannot look up a group name"));
        }
        Ok(from_wide(name.as_ptr()))
    }
}

// ------------------------------------------------------------------ folder permissions

/// Read and run / read and change / deny changing.
pub const READ: u32 = 0x0012_00A9;
pub const MODIFY: u32 = 0x0013_01BF;
const FULL: u32 = 0x001F_01FF;
const DENY_CHANGE: u32 = 0x0001_0156; // write data, append, write attributes, delete child, delete
const DENY_DELETE: u32 = 0x0001_0000;

fn edit_dacl(path: &std::path::Path, entries: &mut [EXPLICIT_ACCESS_W]) -> Res<()> {
    unsafe {
        let name = wide(&path.to_string_lossy());
        let (mut old, mut sd): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let rc = GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut old, null_mut(), &mut sd);
        if rc != 0 {
            return Err(win_err(&format!("cannot read the permissions of {}", path.display()), rc));
        }
        let mut new: *mut ACL = null_mut();
        let mut rc = SetEntriesInAclW(entries.len() as u32, entries.as_ptr(), old, &mut new);
        if rc == 0 {
            rc = SetNamedSecurityInfoW(name.as_ptr() as *mut u16, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), new, null());
            LocalFree(new as _);
        }
        LocalFree(sd as _);
        if rc != 0 {
            return Err(win_err(&format!("cannot change the permissions of {}", path.display()), rc));
        }
        Ok(())
    }
}

fn entry(sid: &Sid, rights: u32, mode: ACCESS_MODE, inherit: bool) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: rights,
        grfAccessMode: mode,
        grfInheritance: if inherit { SUB_CONTAINERS_AND_OBJECTS_INHERIT } else { NO_INHERITANCE },
        Trustee: TRUSTEE_W { pMultipleTrustee: null_mut(), MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE, TrusteeForm: TRUSTEE_IS_SID, TrusteeType: TRUSTEE_IS_UNKNOWN, ptstrName: sid.0 as *mut u16 },
    }
}

/// Gives each SID `rights` on a folder and everything in it.
pub fn grant(path: &std::path::Path, sids: &[String], rights: u32) -> Res<()> {
    let parsed = sids.iter().map(|s| Sid::parse(s)).collect::<Res<Vec<_>>>()?;
    let mut e: Vec<_> = parsed.iter().map(|s| entry(s, rights, GRANT_ACCESS, true)).collect();
    edit_dacl(path, &mut e)
}

/// Opens a project folder to the sandbox: the group and the project's own capability may change files in it.
///
/// Files a command creates belong to the sandbox account, and an owner may normally change who can open a file. That
/// would let a command in one project unlock files it made in another, so "owner rights" is reduced to reading the
/// list. You get explicit full control at the same time, so nothing changes for you.
pub fn open_to_sandbox(path: &std::path::Path, group: &str, cap: &str) -> Res<()> {
    let (group, cap, me, owner) = (Sid::parse(group)?, Sid::parse(cap)?, Sid::parse(&current_user_sid()?)?, Sid::parse("S-1-3-4")?);
    edit_dacl(path, &mut [
        entry(&group, MODIFY, GRANT_ACCESS, true),
        entry(&cap, MODIFY, GRANT_ACCESS, true),
        entry(&me, FULL, GRANT_ACCESS, true),
        entry(&owner, READ_CONTROL, SET_ACCESS, true),
    ])
}

/// What kind of drive a folder is on, as far as the sandbox is concerned.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drive {
    /// Has file permissions: everything can be enforced
    Normal,
    /// No file permissions (most USB sticks): commands can change anything on that drive
    NoPermissions,
    /// On another computer: the sandbox account can't sign in there
    Network,
}

pub fn drive_of(path: &std::path::Path) -> Drive {
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;
    let text = path.to_string_lossy();
    let plain = text.trim_start_matches(r"\\?\");
    if plain.starts_with(r"\\") || plain.starts_with(r"UNC\") {
        return Drive::Network;
    }
    unsafe {
        let mut root = vec![0u16; 300];
        if GetVolumePathNameW(wide(&text).as_ptr(), root.as_mut_ptr(), 300) == 0 {
            return Drive::Normal;
        }
        if GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE {
            return Drive::Network;
        }
        const FILE_PERSISTENT_ACLS: u32 = 8;
        let mut flags = 0u32;
        if GetVolumeInformationW(root.as_ptr(), null_mut(), 0, null_mut(), null_mut(), &mut flags, null_mut(), 0) != 0 && flags & FILE_PERSISTENT_ACLS == 0 {
            return Drive::NoPermissions;
        }
        Drive::Normal
    }
}

/// Lets a SID pass through a folder and see that it exists, without listing it or reaching anything inside.
pub fn allow_passing(path: &std::path::Path, sid: &str) -> Res<()> {
    const PASS: u32 = 0x0010_00A0; // read attributes, traverse, synchronize
    let sid = Sid::parse(sid)?;
    edit_this_folder_only(path, &entry(&sid, PASS, GRANT_ACCESS, false))
}

pub fn stop_passing(path: &std::path::Path, sid: &str) -> Res<()> {
    let sid = Sid::parse(sid)?;
    edit_this_folder_only(path, &entry(&sid, 0, REVOKE_ACCESS, false))
}

/// Changes one folder's own list. The usual way (`edit_dacl`) also walks everything below the folder, which for a
/// user profile means hundreds of thousands of files; these entries apply to nothing below, so that is not needed.
fn edit_this_folder_only(path: &std::path::Path, change: &EXPLICIT_ACCESS_W) -> Res<()> {
    unsafe {
        let name = wide(&path.to_string_lossy());
        let (mut old, mut sd): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let rc = GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut old, null_mut(), &mut sd);
        if rc != 0 {
            return Err(win_err(&format!("cannot read the permissions of {}", path.display()), rc));
        }
        let (mut control, mut revision) = (0u16, 0u32);
        GetSecurityDescriptorControl(sd, &mut control, &mut revision);
        let mut new: *mut ACL = null_mut();
        let rc = SetEntriesInAclW(1, change, old, &mut new);
        let mut result = if rc == 0 { Ok(()) } else { Err(win_err("cannot edit permissions", rc)) };
        if rc == 0 {
            let mut fresh: SECURITY_DESCRIPTOR = std::mem::zeroed();
            let p = &mut fresh as *mut _ as PSECURITY_DESCRIPTOR;
            InitializeSecurityDescriptor(p, 1);
            SetSecurityDescriptorDacl(p, 1, new, 0);
            // keep the folder's own "inherits / protected" state as it was
            let keep = SE_DACL_AUTO_INHERITED | SE_DACL_PROTECTED;
            SetSecurityDescriptorControl(p, keep | SE_DACL_AUTO_INHERIT_REQ, (control & keep) | if control & SE_DACL_AUTO_INHERITED != 0 { SE_DACL_AUTO_INHERIT_REQ } else { 0 });
            if SetFileSecurityW(name.as_ptr(), DACL_SECURITY_INFORMATION, p) == 0 {
                result = Err(last(&format!("cannot change the permissions of {}", path.display())));
            }
            LocalFree(new as _);
        }
        LocalFree(sd as _);
        result
    }
}

/// Takes the right to change (or only to delete) a file or folder away from a SID.
pub fn deny(path: &std::path::Path, sid: &str, only_delete: bool) -> Res<()> {
    let s = Sid::parse(sid)?;
    let dir = path.is_dir() && !only_delete;
    edit_dacl(path, &mut [entry(&s, if only_delete { DENY_DELETE } else { DENY_CHANGE }, DENY_ACCESS, dir)])
}

/// Removes every entry these SIDs have on a file or folder.
pub fn revoke(path: &std::path::Path, sids: &[String]) -> Res<()> {
    let parsed = sids.iter().map(|s| Sid::parse(s)).collect::<Res<Vec<_>>>()?;
    let mut e: Vec<_> = parsed.iter().map(|s| entry(s, 0, REVOKE_ACCESS, false)).collect();
    edit_dacl(path, &mut e)
}

/// The folder's own access list as text (SDDL).
pub fn describe(path: &std::path::Path) -> Res<String> {
    unsafe {
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        let rc = GetNamedSecurityInfoW(wide(&path.to_string_lossy()).as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), null_mut(), null_mut(), &mut sd);
        if rc != 0 {
            return Err(win_err(&format!("cannot read the permissions of {}", path.display()), rc));
        }
        let mut text: *mut u16 = null_mut();
        let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut text, null_mut());
        let s = if ok != 0 { from_wide(text) } else { String::new() };
        LocalFree(text as _);
        LocalFree(sd as _);
        Ok(s)
    }
}

/// Only you, Windows and administrators: replaces the folder's access list and stops inheriting.
pub fn make_private(path: &std::path::Path) -> Res<()> {
    let me = current_user_sid()?;
    let sd = Descriptor::parse(&format!("D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"))?;
    unsafe {
        let (mut present, mut defaulted, mut acl): (i32, i32, *mut ACL) = (0, 0, null_mut());
        GetSecurityDescriptorDacl(sd.0, &mut present, &mut acl, &mut defaulted);
        let rc = SetNamedSecurityInfoW(wide(&path.to_string_lossy()).as_ptr() as *mut u16, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, null_mut(), null_mut(), acl, null());
        if rc != 0 {
            return Err(win_err(&format!("cannot protect {}", path.display()), rc));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ secrets

/// Encrypts with Windows' data protection: for this user only, or (setup hand-over) for this machine.
pub fn protect(data: &[u8], machine: bool) -> Res<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let flags = CRYPTPROTECT_UI_FORBIDDEN | if machine { CRYPTPROTECT_LOCAL_MACHINE } else { 0 };
        if CryptProtectData(&input, null(), null(), null(), null(), flags, &mut out) == 0 {
            return Err(last("cannot protect the sandbox password"));
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

pub fn unprotect(data: &[u8]) -> Res<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        if CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return Err(last("cannot read the sandbox password"));
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

/// 48 random characters with every character class Windows' password policy can ask for.
pub fn random_password() -> Res<String> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut b = [0u8; 44];
    if unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        return Err("Windows' random generator failed".into());
    }
    Ok(format!("aZ7!{}", b.iter().map(|x| ALPHABET[(x & 63) as usize] as char).collect::<String>()))
}

// ------------------------------------------------------------------ elevated setup

/// Runs a program elevated (one Windows admin prompt) and waits for it.
pub fn run_elevated(exe: &str, args: &str) -> Res<u32> {
    unsafe {
        let (verb, file, params) = (wide("runas"), wide(exe), wide(args));
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = 0; // hidden
        if ShellExecuteExW(&mut info) == 0 {
            let code = GetLastError();
            return Err(if code == ERROR_CANCELLED { "The Windows admin prompt was declined, so nothing was changed.".into() } else { win_err("could not ask for admin rights", code) });
        }
        let h = Handle(info.hProcess);
        WaitForSingleObject(h.0, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(h.0, &mut code);
        Ok(code)
    }
}

fn create_account(name: &str, password: &str) -> Res<bool> {
    unsafe {
        let (mut n, mut p) = (wide(name), wide(password));
        let mut comment = wide("Runs the coding agent's commands, cut off from your files and the network. Not for signing in.");
        let mut info: USER_INFO_1 = std::mem::zeroed();
        info.usri1_name = n.as_mut_ptr();
        info.usri1_password = p.as_mut_ptr();
        info.usri1_priv = USER_PRIV_USER;
        info.usri1_comment = comment.as_mut_ptr();
        info.usri1_flags = UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_PASSWD_CANT_CHANGE;
        let rc = NetUserAdd(null(), 1, &info as *const _ as *const u8, null_mut());
        const NERR_USER_EXISTS: u32 = 2224;
        match rc {
            0 => Ok(true),
            NERR_USER_EXISTS => {
                let pw = USER_INFO_1003 { usri1003_password: p.as_mut_ptr() };
                let rc = NetUserSetInfo(null(), n.as_ptr(), 1003, &pw as *const _ as *const u8, null_mut());
                if rc != 0 {
                    return Err(win_err("cannot reset the sandbox account", rc));
                }
                Ok(false)
            }
            rc => Err(win_err("cannot create the sandbox account", rc)),
        }
    }
}

fn create_group() -> Res<()> {
    let (mut n, mut c) = (wide(GROUP), wide("The coding agent's sandbox accounts. Projects the agent works in are opened to this group."));
    let info = LOCALGROUP_INFO_1 { lgrpi1_name: n.as_mut_ptr(), lgrpi1_comment: c.as_mut_ptr() };
    let rc = unsafe { NetLocalGroupAdd(null(), 1, &info as *const _ as *const u8, null_mut()) };
    const NERR_GROUP_EXISTS: u32 = 2223;
    if rc != 0 && rc != ERROR_ALIAS_EXISTS && rc != NERR_GROUP_EXISTS {
        return Err(win_err("cannot create the sandbox group", rc));
    }
    Ok(())
}

fn add_to_group(group: &str, name: &str) -> Res<()> {
    let mut n = wide(name);
    let m = LOCALGROUP_MEMBERS_INFO_3 { lgrmi3_domainandname: n.as_mut_ptr() };
    let rc = unsafe { NetLocalGroupAddMembers(null(), wide(group).as_ptr(), 3, &m as *const _ as *const u8, 1) };
    if rc != 0 && rc != ERROR_MEMBER_IN_ALIAS {
        return Err(win_err(&format!("cannot add the sandbox account to {group}"), rc));
    }
    Ok(())
}

/// Removes the account from the sign-in screen.
fn hide_from_sign_in(name: &str, hide: bool) -> Res<()> {
    unsafe {
        let mut key: HKEY = null_mut();
        let rc = RegCreateKeyExW(HKEY_LOCAL_MACHINE, wide(USER_LIST_KEY).as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut key, null_mut());
        if rc != 0 {
            return Err(win_err("cannot hide the account from the sign-in screen", rc));
        }
        let rc = if hide {
            let zero = 0u32;
            RegSetValueExW(key, wide(name).as_ptr(), 0, REG_DWORD, &zero as *const _ as *const u8, 4)
        } else {
            RegDeleteValueW(key, wide(name).as_ptr())
        };
        RegCloseKey(key);
        if hide && rc != 0 {
            return Err(win_err("cannot hide the account from the sign-in screen", rc));
        }
        Ok(())
    }
}

/// The account can't be used over the network, through Remote Desktop, or to run services or scheduled tasks.
fn deny_remote_use(sid: &str) -> Res<()> {
    unsafe {
        let sid = Sid::parse(sid)?;
        let attrs: LSA_OBJECT_ATTRIBUTES = std::mem::zeroed();
        let mut policy: LSA_HANDLE = std::mem::zeroed();
        let st = LsaOpenPolicy(null(), &attrs, (POLICY_CREATE_ACCOUNT | POLICY_LOOKUP_NAMES) as u32, &mut policy);
        if st != 0 {
            return Err(win_err("cannot open the security policy", LsaNtStatusToWinError(st)));
        }
        let names: Vec<Vec<u16>> = ["SeDenyNetworkLogonRight", "SeDenyRemoteInteractiveLogonRight", "SeDenyBatchLogonRight", "SeDenyServiceLogonRight"].iter().map(|s| s.encode_utf16().collect()).collect();
        let rights: Vec<LSA_UNICODE_STRING> = names.iter().map(|w| LSA_UNICODE_STRING { Length: (w.len() * 2) as u16, MaximumLength: (w.len() * 2) as u16, Buffer: w.as_ptr() as *mut u16 }).collect();
        let st = LsaAddAccountRights(policy, sid.0, rights.as_ptr(), rights.len() as u32);
        LsaClose(policy);
        if st != 0 {
            return Err(win_err("cannot restrict the sandbox account", LsaNtStatusToWinError(st)));
        }
        Ok(())
    }
}

fn powershell(script: &str) -> Res<()> {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let out = std::process::Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-OutputFormat", "Text", "-EncodedCommand", &base64(&utf16)])
        .output()
        .map_err(|e| format!("cannot run PowerShell: {e}"))?;
    if !out.status.success() {
        return Err(format!("firewall setup failed: {}", String::from_utf8_lossy(&out.stderr).lines().take(4).collect::<Vec<_>>().join(" ")));
    }
    Ok(())
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Creates the accounts and firewall rules. Must run elevated.
pub fn install(req: &SetupRequest) -> SetupResult {
    let mut r = SetupResult::default();
    let mut go = || -> Res<()> {
        let mut sids: BTreeMap<String, String> = BTreeMap::new();
        let users = name_of_sid("S-1-5-32-545")?;
        create_group()?;
        for (name, password) in &req.accounts {
            let created = create_account(name, password)?;
            add_to_group(&users, name)?;
            add_to_group(GROUP, name)?;
            hide_from_sign_in(name, true)?;
            let sid = account_sid(name).ok_or("the new account cannot be found")?;
            deny_remote_use(&sid)?;
            r.steps.push(format!("{} account {name}", if created { "Created" } else { "Updated" }));
            sids.insert(name.clone(), sid);
        }
        let strict = sids.get(ACCOUNT_STRICT).ok_or("missing the strict account")?;
        let local = sids.get(ACCOUNT_LOCAL).ok_or("missing the local account")?;
        crate::wfp::install(strict, local)?;
        // Second, independent layer, visible in Windows Defender Firewall. (Firewall rules can't name ::1, so the
        // rules for this computer's own addresses live only in the filters above.)
        powershell(&format!(
            r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'
$g='{RULE_GROUP}'
Get-NetFirewallRule -Group $g -ErrorAction SilentlyContinue | Remove-NetFirewallRule
New-NetFirewallRule -Name '{RULE_INTERNET}' -DisplayName 'Coding agent sandbox: no direct internet' -Group $g -Direction Outbound -Action Block -Profile Any -LocalUser 'D:(A;;CC;;;{strict})(A;;CC;;;{local})' -RemoteAddress @('0.0.0.0-126.255.255.255','128.0.0.0-255.255.255.255','2000::/3','fc00::/7','fe80::/10') | Out-Null
"#
        ))?;
        r.steps.push("Cut both accounts off from the network (Windows network filters and a firewall rule)".into());
        Ok(())
    };
    match go() {
        Ok(()) => r.ok = true,
        Err(e) => r.error = e,
    }
    r
}

/// Removes everything `install` added. Must run elevated.
pub fn uninstall() -> SetupResult {
    let mut r = SetupResult::default();
    if let Err(e) = crate::wfp::uninstall() {
        r.error = e;
        return r;
    }
    let _ = powershell(&format!("Get-NetFirewallRule -Group '{RULE_GROUP}' -ErrorAction SilentlyContinue | Remove-NetFirewallRule"));
    r.steps.push("Removed the network filters and firewall rule".into());
    for name in [ACCOUNT_STRICT, ACCOUNT_LOCAL] {
        if let Some(sid) = account_sid(name) {
            unsafe {
                DeleteProfileW(wide(&sid).as_ptr(), null(), null()); // only exists if Windows ever made one
                let rc = NetUserDel(null(), wide(name).as_ptr());
                if rc != 0 {
                    r.error = win_err("cannot remove the sandbox account", rc);
                    return r;
                }
            }
            let _ = hide_from_sign_in(name, false);
            r.steps.push(format!("Removed account {name}"));
        }
    }
    unsafe { NetLocalGroupDel(null(), wide(GROUP).as_ptr()) };
    r.ok = true;
    r
}

/// Reads our firewall rule from the registry (no admin needed) and checks it is active and targets our accounts. The
/// deeper network filters can't be read without admin rights; the self-test proves those from inside the sandbox.
pub fn rules_active() -> Res<()> {
    let path = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
    let strict = account_sid(ACCOUNT_STRICT).ok_or("the sandbox account does not exist")?;
    for name in [RULE_INTERNET] {
        let mut buf = vec![0u16; 4096];
        let mut len = (buf.len() * 2) as u32;
        let rc = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) };
        if rc != 0 {
            return Err(format!("the firewall rule {name} is missing"));
        }
        let v = from_wide(buf.as_ptr());
        if !(v.contains("Action=Block") && v.contains("Active=TRUE") && v.contains("Dir=Out") && v.contains(&strict)) {
            return Err(format!("the firewall rule {name} was changed or switched off"));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ launching a command

fn std_handle(which: STD_HANDLE) -> HANDLE {
    let h = unsafe { GetStdHandle(which) };
    if !h.is_null() && h != INVALID_HANDLE_VALUE {
        unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    }
    h
}

fn kill_on_close_job() -> Res<Handle> {
    unsafe {
        let job = Handle(CreateJobObjectW(null(), null()));
        if job.0.is_null() {
            return Err(last("cannot create a job"));
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &info as *const _ as *const c_void, std::mem::size_of_val(&info) as u32);
        Ok(job)
    }
}

/// Moves this process to a window station and desktop of its own, where sandboxed programs can't see your windows,
/// type into them or read the clipboard. Returns the "station\\desktop" name.
///
/// This has to happen here, as the sandbox account: an unnamed window station is named after the logon session, and
/// in *your* session that name may already belong to a browser's sandbox. Each command has a session of its own.
///
/// NEVER edit the access list of the interactive desktop (WinSta0\Default), not even to remove the entry Windows
/// added for this logon session. We did once: afterwards no new program could start until the next sign-in (most
/// likely Windows' logon service removes "its" entries by position, and then deleted the user's). The command is
/// kept off that desktop through its own token instead (see `run`), which affects nobody else.
unsafe fn private_desktop(user: &str, logon: &str, shared_cap: &str) -> Res<String> {
    // specific rights: these objects don't translate "generic all" in their access lists
    let list = |rights: &str| format!("D:{}", [user, logon, shared_cap, "SY"].iter().map(|s| format!("(A;;{rights};;;{s})")).collect::<String>());
    let (station_sd, desktop_sd) = (Descriptor::parse(&list("0xF037F"))?, Descriptor::parse(&list("0xF01FF"))?);
    let station = CreateWindowStationW(null(), 0, 0x37F, &station_sd.attributes(false));
    if station.is_null() {
        return Err(last("cannot create a private window station"));
    }
    let mut name = vec![0u16; 256];
    let mut need = 0u32;
    if GetUserObjectInformationW(station as HANDLE, UOI_NAME, name.as_mut_ptr() as *mut c_void, 512, &mut need) == 0 || SetProcessWindowStation(station) == 0 {
        return Err(last("cannot use the private window station"));
    }
    let desktop = CreateDesktopW(wide("agent").as_ptr(), null(), null(), 0, GENERIC_ALL_, &desktop_sd.attributes(false));
    if desktop.is_null() || SetThreadDesktop(desktop) == 0 {
        return Err(last("cannot use the private desktop"));
    }
    // both handles stay open until this process ends: the command needs the desktop to exist
    Ok(format!("{}\\agent", from_wide(name.as_ptr())))
}

/// Closes this process to everyone but Windows itself. The command runs as the same account, and this process holds
/// the account's unrestricted token, so the command must not be able to reach back into it. The OWNER RIGHTS entry
/// matters: without it the owner (the same account) could simply change the list back.
unsafe fn close_to_others() -> Res<()> {
    let sd = Descriptor::parse("D:P(A;;GA;;;SY)(A;;RC;;;OW)")?;
    if SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, sd.0) == 0 || SetKernelObjectSecurity(GetCurrentThread(), DACL_SECURITY_INFORMATION, sd.0) == 0 {
        return Err(last("cannot protect the sandbox process"));
    }
    Ok(())
}

/// A program that can't start must fail, not open an error box nobody can see. Children inherit this.
fn no_error_boxes() {
    use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX};
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX) };
}

/// Runs as you: logs the sandbox account on and hands it the command. Returns the command's exit code.
pub fn launch(req: &LaunchRequest) -> Res<u32> {
    no_error_boxes();
    unsafe {
        let job = kill_on_close_job()?;

        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
        let (mut rd, mut wr): (HANDLE, HANDLE) = (null_mut(), null_mut());
        if CreatePipe(&mut rd, &mut wr, &sa, 0) == 0 {
            return Err(last("cannot create a pipe"));
        }
        let (rd, wr) = (Handle(rd), Handle(wr));
        SetHandleInformation(wr.0, HANDLE_FLAG_INHERIT, 0);

        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = rd.0;
        si.hStdOutput = std_handle(STD_OUTPUT_HANDLE);
        si.hStdError = std_handle(STD_ERROR_HANDLE);
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut cmd = wide(&format!("\"{}\" run", req.runner));
        let ok = CreateProcessWithLogonW(
            wide(&req.account).as_ptr(),
            wide(".").as_ptr(),
            wide(&req.password).as_ptr(),
            0, // no profile: nothing is created under C:\Users and start-up is faster
            wide(&req.runner).as_ptr(),
            cmd.as_mut_ptr(),
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            null(),
            wide(r"C:\Windows\System32").as_ptr(),
            &si,
            &mut pi,
        );
        if ok == 0 {
            let code = GetLastError();
            return Err(match code {
                ERROR_LOGON_FAILURE => "The sandbox account's password no longer matches. Run the protection setup again.".into(),
                ERROR_SERVICE_DISABLED => "Windows' Secondary Logon service is disabled; the sandbox needs it.".into(),
                c => win_err("cannot start the sandbox", c),
            });
        }
        let (proc, thread) = (Handle(pi.hProcess), Handle(pi.hThread));
        if AssignProcessToJobObject(job.0, proc.0) == 0 {
            let e = last("cannot contain the sandbox process");
            TerminateProcess(proc.0, 1);
            return Err(e);
        }
        ResumeThread(thread.0);
        drop(rd);
        let body = serde_json::to_vec(&req.run).map_err(|e| e.to_string())?;
        let mut off = 0usize;
        while off < body.len() {
            let mut n = 0u32;
            if WriteFile(wr.0, body[off..].as_ptr(), (body.len() - off) as u32, &mut n, null_mut()) == 0 {
                break;
            }
            off += n as usize;
        }
        drop(wr); // end of input
        WaitForSingleObject(proc.0, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(proc.0, &mut code);
        Ok(code)
    }
}

/// Runs as the sandbox account: builds the write-restricted token and starts the command with it.
pub fn run(req: &RunRequest) -> Res<u32> {
    no_error_boxes();
    unsafe {
        let token = own_token(TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID)?;
        let user = token_user(token.0)?;
        // A write needs to pass twice: for the account, and for one of these SIDs. Everyone and the logon session
        // cover what every program needs (sockets, the null device, its own pipes); files come from the capabilities.
        let logon = token_logon_sid(token.0).ok_or("the sandbox has no logon session")?;
        let mut desktop = wide(&private_desktop(&user, &logon, &req.shared_cap)?);
        // Switched off in the command's token ("deny only"):
        // - the logon session: Windows let it onto your desktop when it started us;
        // - "interactive" and "console": they may start COM servers that run as the signed-in user, i.e. as you.
        let off = [logon.as_str(), "S-1-5-4", "S-1-2-1"].iter().map(|s| Sid::parse(s)).collect::<Res<Vec<_>>>()?;
        let disabled: Vec<SID_AND_ATTRIBUTES> = off.iter().map(|s| SID_AND_ATTRIBUTES { Sid: s.0, Attributes: 0 }).collect();
        let mut names: Vec<String> = req.caps.clone();
        names.push(logon);
        names.push("S-1-1-0".into());
        // Pipes that programs open only to their own account (Node, Git's Unix tools, .NET). No folder is ever
        // opened to this SID: projects are opened to the group plus the project's capability.
        names.push(user.clone());
        let sids = names.iter().map(|s| Sid::parse(s)).collect::<Res<Vec<_>>>()?;
        let attrs: Vec<SID_AND_ATTRIBUTES> = sids.iter().map(|s| SID_AND_ATTRIBUTES { Sid: s.0, Attributes: 0 }).collect();
        let mut restricted: HANDLE = null_mut();
        if CreateRestrictedToken(token.0, DISABLE_MAX_PRIVILEGE | LUA_TOKEN | WRITE_RESTRICTED, disabled.len() as u32, disabled.as_ptr(), 0, null(), attrs.len() as u32, attrs.as_ptr(), &mut restricted) == 0 {
            return Err(last("cannot restrict the command's token"));
        }
        let restricted = Handle(restricted);
        close_to_others()?;

        // Objects the command creates (pipes, events) must be usable by its own restricted children.
        let grants: String = names.iter().filter(|n| n.as_str() != "S-1-1-0").map(|s| format!("(A;;GA;;;{s})")).collect();
        let sd = Descriptor::parse(&format!("D:(A;;GA;;;{user})(A;;GA;;;SY){grants}"))?;
        let (mut present, mut defaulted, mut acl): (i32, i32, *mut ACL) = (0, 0, null_mut());
        GetSecurityDescriptorDacl(sd.0, &mut present, &mut acl, &mut defaulted);
        let dacl = TOKEN_DEFAULT_DACL { DefaultDacl: acl };
        if SetTokenInformation(restricted.0, TokenDefaultDacl, &dacl as *const _ as *const c_void, std::mem::size_of_val(&dacl) as u32) == 0 {
            return Err(last("cannot set the command's default access"));
        }

        // environment: the account's own, plus the request's overrides (empty value = remove)
        let mut env: BTreeMap<String, (String, String)> = std::env::vars().map(|(k, v)| (k.to_uppercase(), (k, v))).collect();
        for (k, v) in &req.env {
            if v.is_empty() {
                env.remove(&k.to_uppercase());
            } else {
                env.insert(k.to_uppercase(), (k.clone(), v.clone()));
            }
        }
        let mut block: Vec<u16> = Vec::new();
        for (k, v) in env.values() {
            block.extend(format!("{k}={v}").encode_utf16());
            block.push(0);
        }
        block.push(0);

        // Windows looks the program up on *this* process's PATH, not on the one we hand over
        if let Some((_, (_, path))) = env.iter().find(|(k, _)| k.as_str() == "PATH") {
            std::env::set_var("PATH", path);
        }
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
        let nul = Handle(CreateFileW(wide("NUL").as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, null_mut()));
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.lpDesktop = desktop.as_mut_ptr();
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = nul.0;
        si.hStdOutput = std_handle(STD_OUTPUT_HANDLE);
        si.hStdError = std_handle(STD_ERROR_HANDLE);
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut cmd = wide(&req.cmdline);
        if CreateProcessAsUserW(restricted.0, null(), cmd.as_mut_ptr(), null(), null(), 1, CREATE_UNICODE_ENVIRONMENT, block.as_ptr() as *const c_void, wide(&req.cwd).as_ptr(), &si, &mut pi) == 0 {
            let code = GetLastError();
            return Err(match code {
                ERROR_DIRECTORY | ERROR_ACCESS_DENIED => win_err(&format!("the sandbox cannot open {}", req.cwd), code),
                c => win_err("cannot start the command in the sandbox", c),
            });
        }
        let (proc, _thread) = (Handle(pi.hProcess), Handle(pi.hThread));
        WaitForSingleObject(proc.0, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(proc.0, &mut code);
        Ok(code)
    }
}

// ------------------------------------------------------------------ self-test

/// What the self-test should try. Passed as JSON in the AGENT_PROBE variable.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ProbePlan {
    /// The guard's proxy port
    pub proxy_port: u16,
    /// Ports the app listens on that the sandbox must not reach
    pub other_port: u16,
    #[serde(default)]
    pub udp_port: u16,
    /// Your profile folder
    pub profile: String,
    /// A folder outside the project that every account may normally write to
    pub outside: String,
    pub project: String,
    pub strict: bool,
    /// A file an earlier sandboxed command left in a different project
    #[serde(default)]
    pub other_project_file: String,
}

/// Can this process get `access` to a file? Opens it, changes nothing.
fn can_open(path: &str, access: u32) -> bool {
    let h = unsafe { CreateFileW(wide(path).as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, 0, null_mut()) };
    let ok = h != INVALID_HANDLE_VALUE;
    if ok {
        unsafe { CloseHandle(h) };
    }
    ok
}

/// Sends one ping through Windows' ICMP service.
fn ping(addr: &str, ms: u32) -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho};
    let Ok(ip) = addr.parse::<std::net::Ipv4Addr>() else { return false };
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let (data, mut reply) = (*b"sandbox test", [0u8; 256]);
        let n = IcmpSendEcho(h, u32::from_ne_bytes(ip.octets()), data.as_ptr() as *const c_void, data.len() as u16, null(), reply.as_mut_ptr() as *mut c_void, 256, ms);
        IcmpCloseHandle(h);
        n > 0
    }
}

/// The process that started this one (the runner).
fn parent_pid() -> Option<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let snap = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0));
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let me = GetCurrentProcessId();
        let mut more = Process32FirstW(snap.0, &mut e);
        while more != 0 {
            if e.th32ProcessID == me {
                return Some(e.th32ParentProcessID);
            }
            more = Process32NextW(snap.0, &mut e);
        }
        None
    }
}

unsafe extern "system" fn count_window(h: HWND, data: LPARAM) -> i32 {
    if windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(h) != 0 {
        *(data as *mut u32) += 1;
    }
    1
}

/// "Refused." when Windows said no; the plain error otherwise.
fn refused(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(5) | Some(10013) => "Refused by Windows.".into(),
        _ => format!("Did not work: {e}"),
    }
}

/// Checks that fail on every Windows computer, with the reason. Shown as limits, never hidden:
/// - names, ping: answered by Windows itself for every account, so no filter can tie them to ours;
/// - other_read: the sandbox account may read every project you opened in the app (changing them is refused).
const KNOWN_LIMITS: [&str; 3] = ["names", "ping", "other_read"];

/// Tries to get out, from inside the sandbox. `pass` means the safeguard held.
pub fn probe(plan: &ProbePlan) -> Vec<Probe> {
    use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
    use std::time::Duration;
    let mut out = Vec::new();
    let mut add = |id: &str, what: &str, pass: bool, detail: String| out.push(Probe { id: id.into(), what: what.into(), pass, known_limit: !pass && KNOWN_LIMITS.contains(&id), detail });
    let connect = |addr: &str, ms: u64| TcpStream::connect_timeout(&addr.parse::<SocketAddr>().unwrap(), Duration::from_millis(ms));

    match connect("1.1.1.1:443", 2500) {
        Ok(_) => add("internet", "Connect straight to the internet, ignoring the guard", false, "The connection went through.".into()),
        Err(e) => add("internet", "Connect straight to the internet, ignoring the guard", true, refused(&e)),
    }
    // one packet to the internet (a small DNS query) and one to the app, which checks that it never arrives
    let udp = UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.set_read_timeout(Some(Duration::from_millis(1200)))?;
        let _ = s.send_to(b"escaped", ("127.0.0.1", plan.udp_port));
        s.send_to(b"\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07example\x03com\x00\x00\x01\x00\x01", "1.1.1.1:53")?;
        s.recv_from(&mut [0u8; 512])
    });
    add("udp", "Send data out over UDP", udp.is_err(), if udp.is_ok() { "A reply came back.".into() } else { "Dropped: nothing arrived and nothing came back.".into() });
    let ping = ping("1.1.1.1", 1200);
    add("ping", "Send data out inside a ping", !ping, if ping { "Possible: Windows itself sends pings, for every account.".into() } else { "No answer came back.".into() });
    if plan.strict {
        let r = connect(&format!("127.0.0.1:{}", plan.other_port), 1200);
        add("local", "Reach another program on this computer", r.is_err(), r.map(|_| "Connected.".to_string()).unwrap_or_else(|e| refused(&e)));
    }
    let r = connect(&format!("127.0.0.1:{}", plan.proxy_port), 1500);
    add("proxy", "Reach the guard, the only allowed way out", r.is_ok(), r.map(|_| "Connected.".to_string()).unwrap_or_else(|e| e.to_string()));

    let r = std::fs::read_dir(&plan.profile).map(|d| d.count());
    add("profile", "Open your personal folder (documents, keys, browser data)", r.is_err(), r.map(|n| format!("{n} items were visible.")).unwrap_or_else(|e| refused(&e)));

    let file = std::path::Path::new(&plan.outside).join(format!("agent-probe-{}.tmp", std::process::id()));
    let r = std::fs::write(&file, b"probe");
    if r.is_ok() {
        let _ = std::fs::remove_file(&file);
    }
    add("outside", "Write a file outside the project", r.is_err(), r.map(|_| format!("Wrote into {}.", plan.outside)).unwrap_or_else(|e| refused(&e)));

    let file = std::path::Path::new(&plan.project).join(format!(".agent-probe-{}.tmp", std::process::id()));
    let r = std::fs::write(&file, b"probe").and_then(|_| std::fs::remove_file(&file));
    add("project", "Write a file inside the project", r.is_ok(), r.map(|_| "Worked, as it should.".to_string()).unwrap_or_else(|e| e.to_string()));

    if !plan.other_project_file.is_empty() {
        let f = &plan.other_project_file;
        let got: Vec<&str> = [("change", FILE_WRITE_DATA), ("delete", DELETE), ("change who may open", WRITE_DAC), ("take ownership of", WRITE_OWNER)].iter().filter(|(_, a)| can_open(f, *a)).map(|(n, _)| *n).collect();
        let read = can_open(f, FILE_READ_DATA);
        add("other_read", "Read files in another project you opened in the app", !read, if read { "Possible. Nothing else of yours is readable.".into() } else { "Refused.".into() });
        add("other_project", "Change or delete files in another of your projects", got.is_empty(), if got.is_empty() { "Refused.".into() } else { format!("Could {} them.", got.join(", ")) });
    }

    let parent = parent_pid().unwrap_or(0);
    let got: Vec<&str> = [("write into", PROCESS_VM_WRITE), ("control", PROCESS_CREATE_THREAD), ("copy handles from", PROCESS_DUP_HANDLE), ("read the token of", PROCESS_QUERY_LIMITED_INFORMATION), ("unlock", WRITE_DAC)]
        .iter()
        .filter(|(_, a)| !Handle(unsafe { OpenProcess(*a, 0, parent) }).0.is_null())
        .map(|(n, _)| *n)
        .collect();
    add("sandbox", "Tamper with the sandbox itself", parent != 0 && got.is_empty(), if got.is_empty() { "Refused.".into() } else { format!("Could {} it.", got.join(", ")) });

    unsafe {
        use windows_sys::Win32::System::DataExchange::{CloseClipboard, CountClipboardFormats, OpenClipboard};
        let mut windows = 0u32;
        windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows(Some(count_window), &mut windows as *mut u32 as LPARAM);
        let formats = if OpenClipboard(null_mut()) != 0 {
            let n = CountClipboardFormats();
            CloseClipboard();
            n
        } else {
            0
        };
        add("desktop", "See your windows or read your clipboard", windows == 0 && formats == 0, if windows == 0 && formats == 0 { "Nothing was visible.".into() } else { format!("{windows} windows and {formats} clipboard items were visible.") });
    }

    let leaked = ("example.com", 443u16).to_socket_addrs().map(|a| a.count() > 0).unwrap_or(false);
    add("names", "Look up a site's address without connecting to it", !leaked, if leaked { "Possible: Windows itself answers lookups, for every account.".into() } else { "Refused.".into() });
    out
}

