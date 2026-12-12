//! Network filters in the Windows Filtering Platform, the layer underneath Windows Firewall.
//!
//! For the sandbox accounts only: block every outbound connection (TCP, UDP, ping; IPv4 and IPv6), then permit the
//! guard's proxy ports on 127.0.0.1. The "local" account may also reach programs on this computer. Incoming
//! connections are accepted from this computer only. The filters are persistent: they survive restarts and don't
//! depend on Windows Firewall being switched on.

use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{LocalFree, HANDLE};
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::PSECURITY_DESCRIPTOR;
use windows_sys::Win32::System::Rpc::RPC_C_AUTHN_DEFAULT;

use crate::win::wide;
use crate::{PROXY_PORT_FIRST, PROXY_PORT_LAST};

const PROVIDER: GUID = GUID::from_u128(0x6f1d1c52_3a0e_4c7e_9d55_0b7a4ce10a01);
const SUBLAYER: GUID = GUID::from_u128(0x6f1d1c52_3a0e_4c7e_9d55_0b7a4ce10a02);
/// Key of the n-th filter. Fixed, so that setup and removal are exact.
const fn key(n: u128) -> GUID {
    GUID::from_u128(0x6f1d1c52_3a0e_4c7e_9d55_0b7a4ce10b00 + n)
}
/// Every key we have ever used (6 was an experiment that turned out not to work).
const KEYS: std::ops::RangeInclusive<u128> = 1..=10;

type Res<T> = Result<T, String>;

fn check(what: &str, rc: u32) -> Res<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("{what}: Windows filtering error 0x{rc:08X}"))
    }
}

/// A security descriptor that matches the given accounts, in the form WFP wants.
struct UserMatch {
    sd: PSECURITY_DESCRIPTOR,
    blob: FWP_BYTE_BLOB,
}
impl UserMatch {
    fn new(sids: &[&str]) -> Res<Box<UserMatch>> {
        let sddl = format!("O:SYG:SYD:{}", sids.iter().map(|s| format!("(A;;CC;;;{s})")).collect::<String>());
        let (mut sd, mut len): (PSECURITY_DESCRIPTOR, u32) = (null_mut(), 0);
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(&sddl).as_ptr(), SDDL_REVISION_1, &mut sd, &mut len) } == 0 {
            return Err("cannot build the account filter".into());
        }
        Ok(Box::new(UserMatch { sd, blob: FWP_BYTE_BLOB { size: len, data: sd as *mut u8 } }))
    }
    fn condition(&mut self) -> FWPM_FILTER_CONDITION0 {
        condition(FWPM_CONDITION_ALE_USER_ID, FWP_MATCH_EQUAL, FWP_SECURITY_DESCRIPTOR_TYPE, FWP_CONDITION_VALUE0_0 { sd: &mut self.blob })
    }
}
impl Drop for UserMatch {
    fn drop(&mut self) {
        unsafe { LocalFree(self.sd as _) };
    }
}

fn condition(field: GUID, how: FWP_MATCH_TYPE, kind: FWP_DATA_TYPE, value: FWP_CONDITION_VALUE0_0) -> FWPM_FILTER_CONDITION0 {
    FWPM_FILTER_CONDITION0 { fieldKey: field, matchType: how, conditionValue: FWP_CONDITION_VALUE0 { r#type: kind, Anonymous: value } }
}

fn engine() -> Res<HANDLE> {
    let mut h: HANDLE = null_mut();
    check("cannot open Windows' network filter", unsafe { FwpmEngineOpen0(null(), RPC_C_AUTHN_DEFAULT as u32, null(), null(), &mut h) })?;
    Ok(h)
}

fn add(engine: HANDLE, key: GUID, layer: GUID, name: &str, block: bool, conditions: &mut [FWPM_FILTER_CONDITION0]) -> Res<()> {
    unsafe {
        let mut title = wide(name);
        let mut provider = PROVIDER;
        let mut f: FWPM_FILTER0 = std::mem::zeroed();
        f.filterKey = key;
        f.displayData.name = title.as_mut_ptr();
        f.flags = FWPM_FILTER_FLAG_PERSISTENT;
        f.providerKey = &mut provider;
        f.layerKey = layer;
        f.subLayerKey = SUBLAYER;
        f.weight = FWP_VALUE0 { r#type: FWP_UINT8, Anonymous: FWP_VALUE0_0 { uint8: if block { 4 } else { 12 } } }; // permits are checked first
        f.numFilterConditions = conditions.len() as u32;
        f.filterCondition = conditions.as_mut_ptr();
        f.action.r#type = if block { FWP_ACTION_BLOCK } else { FWP_ACTION_PERMIT };
        check(&format!("cannot add the filter \"{name}\""), FwpmFilterAdd0(engine, &f, null_mut(), null_mut()))
    }
}

fn clear(engine: HANDLE) {
    unsafe {
        for n in KEYS {
            FwpmFilterDeleteByKey0(engine, &key(n)); // "not found" is fine
        }
        FwpmSubLayerDeleteByKey0(engine, &SUBLAYER);
        FwpmProviderDeleteByKey0(engine, &PROVIDER);
    }
}

pub fn install(strict: &str, local: &str) -> Res<()> {
    let h = engine()?;
    let r = (|| unsafe {
        check("cannot start the filter change", FwpmTransactionBegin0(h, 0))?;
        clear(h);
        let (mut name, mut text) = (wide("Local Coding Agent sandbox"), wide("Cuts the sandbox accounts off from the network, except through the guard"));
        let mut p: FWPM_PROVIDER0 = std::mem::zeroed();
        p.providerKey = PROVIDER;
        p.displayData.name = name.as_mut_ptr();
        p.displayData.description = text.as_mut_ptr();
        p.flags = FWPM_PROVIDER_FLAG_PERSISTENT;
        check("cannot register the filter provider", FwpmProviderAdd0(h, &p, null_mut()))?;
        let mut provider = PROVIDER;
        let mut s: FWPM_SUBLAYER0 = std::mem::zeroed();
        s.subLayerKey = SUBLAYER;
        s.displayData.name = name.as_mut_ptr();
        s.flags = FWPM_SUBLAYER_FLAG_PERSISTENT;
        s.providerKey = &mut provider;
        s.weight = 0xFFFF;
        check("cannot register the filter layer", FwpmSubLayerAdd0(h, &s, null_mut()))?;

        let (mut both, mut only_strict, mut only_local) = (UserMatch::new(&[strict, local])?, UserMatch::new(&[strict])?, UserMatch::new(&[local])?);
        add(h, key(1), FWPM_LAYER_ALE_AUTH_CONNECT_V4, "Sandbox: block all (IPv4)", true, &mut [both.condition()])?;
        add(h, key(2), FWPM_LAYER_ALE_AUTH_CONNECT_V6, "Sandbox: block all (IPv6)", true, &mut [both.condition()])?;
        let port = |p: u16| FWP_VALUE0 { r#type: FWP_UINT16, Anonymous: FWP_VALUE0_0 { uint16: p } };
        let mut range = FWP_RANGE0 { valueLow: port(PROXY_PORT_FIRST), valueHigh: port(PROXY_PORT_LAST) };
        add(h, key(3), FWPM_LAYER_ALE_AUTH_CONNECT_V4, "Sandbox: allow the guard", false, &mut [
            only_strict.condition(),
            condition(FWPM_CONDITION_IP_PROTOCOL, FWP_MATCH_EQUAL, FWP_UINT8, FWP_CONDITION_VALUE0_0 { uint8: 6 }),
            condition(FWPM_CONDITION_IP_REMOTE_ADDRESS, FWP_MATCH_EQUAL, FWP_UINT32, FWP_CONDITION_VALUE0_0 { uint32: 0x7F00_0001 }),
            condition(FWPM_CONDITION_IP_REMOTE_PORT, FWP_MATCH_RANGE, FWP_RANGE_TYPE, FWP_CONDITION_VALUE0_0 { rangeValue: &mut range }),
        ])?;
        let loopback = || condition(FWPM_CONDITION_FLAGS, FWP_MATCH_FLAGS_ALL_SET, FWP_UINT32, FWP_CONDITION_VALUE0_0 { uint32: FWP_CONDITION_FLAG_IS_LOOPBACK });
        add(h, key(4), FWPM_LAYER_ALE_AUTH_CONNECT_V4, "Sandbox (local allowed): this computer (IPv4)", false, &mut [only_local.condition(), loopback()])?;
        add(h, key(5), FWPM_LAYER_ALE_AUTH_CONNECT_V6, "Sandbox (local allowed): this computer (IPv6)", false, &mut [only_local.condition(), loopback()])?;
        // nobody on the network may connect to a server a command starts; programs on this computer may
        add(h, key(7), FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4, "Sandbox: no visitors (IPv4)", true, &mut [both.condition()])?;
        add(h, key(8), FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, "Sandbox: no visitors (IPv6)", true, &mut [both.condition()])?;
        add(h, key(9), FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4, "Sandbox: this computer may connect (IPv4)", false, &mut [both.condition(), loopback()])?;
        add(h, key(10), FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, "Sandbox: this computer may connect (IPv6)", false, &mut [both.condition(), loopback()])?;
        check("cannot apply the filters", FwpmTransactionCommit0(h))
    })();
    if r.is_err() {
        unsafe { FwpmTransactionAbort0(h) };
    }
    unsafe { FwpmEngineClose0(h) };
    r
}

pub fn uninstall() -> Res<()> {
    let h = engine()?;
    clear(h);
    unsafe { FwpmEngineClose0(h) };
    Ok(())
}
