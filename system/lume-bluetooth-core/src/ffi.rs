use crate::bluez_dbus::LibdbusTransport;
use crate::core::BluetoothCore;
use crate::transport::BluezTransport;
use crate::types::{AgentConfig, AgentReply, CoreError, ErrorCode, LUME_AGENT_PATH};
use serde::Deserialize;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::ptr;

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CoreCommand {
    SelectAdapter {
        adapter_path: String,
    },
    SetPowered {
        adapter_path: Option<String>,
        enabled: bool,
    },
    SetDiscoverable {
        adapter_path: Option<String>,
        enabled: bool,
    },
    SetPairable {
        adapter_path: Option<String>,
        enabled: bool,
    },
    StartDiscovery {
        client_id: String,
        adapter_path: Option<String>,
        ttl_ms: Option<u64>,
    },
    StopDiscovery {
        client_id: String,
    },
    Connect {
        device_path: String,
    },
    Disconnect {
        device_path: String,
    },
    Pair {
        device_path: String,
        client_id: String,
    },
    CancelPairing {
        device_path: String,
    },
    SetTrusted {
        device_path: String,
        trusted: bool,
    },
    Rename {
        device_path: String,
        alias: String,
    },
    Remove {
        device_path: String,
    },
    ReplyAgent {
        request_id: u64,
        reply: AgentReply,
    },
    Refresh,
}

impl<T: crate::transport::BluezTransport> BluetoothCore<T> {
    pub fn dispatch_json(&mut self, raw_json: &str, now_ms: u64) -> Result<String, CoreError> {
        let cmd: CoreCommand = serde_json::from_str(raw_json).map_err(|e| CoreError {
            code: ErrorCode::InvalidInput,
            detail: format!("invalid command json: {e}"),
            target_path: None,
            at_ms: now_ms,
        })?;
        match cmd {
            CoreCommand::SelectAdapter { adapter_path } => {
                self.select_adapter(&adapter_path).map_err(|code| CoreError {
                    code,
                    detail: "failed to select adapter".to_string(),
                    target_path: Some(adapter_path),
                    at_ms: now_ms,
                })?;
            }
            CoreCommand::SetPowered {
                adapter_path,
                enabled,
            } => {
                self.set_powered(adapter_path.as_deref(), enabled, now_ms)?;
            }
            CoreCommand::SetDiscoverable {
                adapter_path,
                enabled,
            } => {
                self.set_discoverable(adapter_path.as_deref(), enabled, now_ms)?;
            }
            CoreCommand::SetPairable {
                adapter_path,
                enabled,
            } => {
                self.set_pairable(adapter_path.as_deref(), enabled, now_ms)?;
            }
            CoreCommand::StartDiscovery {
                client_id,
                adapter_path,
                ttl_ms,
            } => {
                self.start_discovery(&client_id, adapter_path.as_deref(), now_ms, ttl_ms)?;
            }
            CoreCommand::StopDiscovery { client_id } => {
                self.stop_discovery(&client_id, now_ms)?;
            }
            CoreCommand::Connect { device_path } => {
                self.connect_device(&device_path, now_ms)?;
            }
            CoreCommand::Disconnect { device_path } => {
                self.disconnect_device(&device_path, now_ms)?;
            }
            CoreCommand::Pair {
                device_path,
                client_id,
            } => {
                self.pair_device(&device_path, &client_id, now_ms)?;
            }
            CoreCommand::CancelPairing { device_path } => {
                self.cancel_pairing(&device_path, now_ms)?;
            }
            CoreCommand::SetTrusted {
                device_path,
                trusted,
            } => {
                self.set_trusted(&device_path, trusted, now_ms)?;
            }
            CoreCommand::Rename { device_path, alias } => {
                self.rename_device(&device_path, &alias, now_ms)?;
            }
            CoreCommand::Remove { device_path } => {
                self.remove_device(&device_path, now_ms)?;
            }
            CoreCommand::ReplyAgent { request_id, reply } => {
                self.submit_agent_reply(request_id, reply, now_ms)?;
            }
            CoreCommand::Refresh => {
                self.sync_from_bluez(now_ms)?;
            }
        }
        Ok(self.snapshot().to_json())
    }
}

pub struct LumeBtHandle {
    core: BluetoothCore<LibdbusTransport>,
    client_id: String,
}

fn write_cstring(out: *mut *mut c_char, s: &str) {
    if out.is_null() {
        return;
    }
    let clean = s.replace('\0', "");
    if let Ok(cs) = CString::new(clean) {
        unsafe { *out = cs.into_raw() };
    } else {
        unsafe { *out = ptr::null_mut() };
    }
}

#[no_mangle]
pub extern "C" fn lume_bt_free_str(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[no_mangle]
pub extern "C" fn lume_bt_create(
    request_default_agent: bool,
    client_id: *const c_char,
    now_ms: u64,
    snapshot_out: *mut *mut c_char,
    err_out: *mut *mut c_char,
) -> *mut LumeBtHandle {
    let cid = if client_id.is_null() {
        "lume-bluetooth-app".to_string()
    } else {
        unsafe { CStr::from_ptr(client_id) }
            .to_string_lossy()
            .into_owned()
    };
    let transport = match LibdbusTransport::connect() {
        Ok(t) => t,
        Err(e) => {
            write_cstring(err_out, &e.message);
            return ptr::null_mut();
        }
    };
    let cfg = AgentConfig {
        register_on_demand: true,
        request_default_agent,
        capability: "KeyboardDisplay".to_string(),
    };
    let mut core = BluetoothCore::new(transport, cfg);
    core.register_client(&cid);
    if let Err(e) = core.sync_from_bluez(now_ms) {
        let json = core.snapshot().to_json();
        write_cstring(snapshot_out, &json);
        write_cstring(err_out, &e.detail);
    } else {
        write_cstring(snapshot_out, &core.snapshot().to_json());
    }
    Box::into_raw(Box::new(LumeBtHandle {
        core,
        client_id: cid,
    }))
}

#[no_mangle]
pub extern "C" fn lume_bt_destroy(handle: *mut LumeBtHandle, now_ms: u64) {
    if handle.is_null() {
        return;
    }
    let mut boxed = unsafe { Box::from_raw(handle) };
    let cid = boxed.client_id.clone();
    boxed.core.unregister_client(&cid, now_ms);
    let _ = boxed.core.transport_mut().unregister_agent(LUME_AGENT_PATH);
}

#[no_mangle]
pub extern "C" fn lume_bt_poll(
    handle: *mut LumeBtHandle,
    wait_ms: i32,
    now_ms: u64,
    snapshot_out: *mut *mut c_char,
    err_out: *mut *mut c_char,
) -> c_int {
    if handle.is_null() {
        write_cstring(err_out, "null handle");
        return 1;
    }
    let h = unsafe { &mut *handle };
    match h.core.poll_and_process(wait_ms, now_ms) {
        Ok(snap) => {
            write_cstring(snapshot_out, &snap.to_json());
            0
        }
        Err(e) => {
            write_cstring(snapshot_out, &h.core.snapshot().to_json());
            write_cstring(err_out, &serde_json::to_string(&e).unwrap_or(e.detail));
            1
        }
    }
}

#[no_mangle]
pub extern "C" fn lume_bt_dispatch(
    handle: *mut LumeBtHandle,
    cmd_json: *const c_char,
    now_ms: u64,
    snapshot_out: *mut *mut c_char,
    err_out: *mut *mut c_char,
) -> c_int {
    if handle.is_null() || cmd_json.is_null() {
        write_cstring(err_out, "invalid FFI argument");
        return 1;
    }
    let h = unsafe { &mut *handle };
    let raw = unsafe { CStr::from_ptr(cmd_json) }.to_string_lossy();
    match h.core.dispatch_json(&raw, now_ms) {
        Ok(snap_json) => {
            write_cstring(snapshot_out, &snap_json);
            0
        }
        Err(e) => {
            write_cstring(snapshot_out, &h.core.snapshot().to_json());
            write_cstring(err_out, &serde_json::to_string(&e).unwrap_or(e.detail));
            1
        }
    }
}
