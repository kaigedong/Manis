//! Audited C-ABI bridge exposing [`manis_service::service::ManisService`] and full desktop
//! runtime lifecycle to native Swift (macOS / iOS) and other non-Rust frontends.
//!
//! Every `extern "C"` entrypoint validates pointers, catches Rust panics before crossing the
//! ABI boundary, and returns heap-allocated UTF-8 JSON strings freed via [`manis_string_free`].

mod desktop;

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Mutex, PoisonError};

use manis_service::service::ManisService;

use crate::desktop::DesktopRuntime;

/// Opaque thread-safe handle owning a live headless [`ManisService`].
pub struct ManisServiceHandle {
    service: Mutex<ManisService>,
}

/// Opaque thread-safe handle owning a full desktop runtime (`ManisService` + single-instance
/// guard + Control API Unix-socket server + managed Mihomo / system proxy / TUN DNS lifecycle).
pub struct ManisDesktopHandle {
    runtime: DesktopRuntime,
}

fn allocate_c_string(text: &str) -> *mut c_char {
    let sanitized = if text.contains('\0') {
        text.replace('\0', " ")
    } else {
        text.to_owned()
    };
    CString::new(sanitized).map_or(ptr::null_mut(), CString::into_raw)
}

fn error_response_json(code: &str, message: &str) -> String {
    serde_json::json!({
        "ok": false,
        "source": "live_daemon",
        "error": {
            "code": code,
            "message": message,
        }
    })
    .to_string()
}

#[allow(unsafe_code)]
unsafe fn write_out_error(out_error: *mut *mut c_char, message: &str) {
    if !out_error.is_null() {
        // SAFETY: caller contract requires `out_error` to be either null or a valid, writable
        // aligned pointer to a `*mut c_char` slot.
        unsafe {
            *out_error = allocate_c_string(message);
        }
    }
}

/// Checks process arguments and runs the headless Agent CLI / stdio MCP server if a subcommand
/// or CLI flag was passed.
///
/// Returns `-1` if no CLI subcommand was passed and the native GUI should launch normally, or
/// a non-negative exit status (`0`, `1`, `2`) if the CLI/MCP ran.
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub extern "C" fn manis_try_run_cli() -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        manis_cli::try_run_from_env_status().map_or(-1, i32::from)
    }))
    .unwrap_or(1)
}

/// Opens a [`ManisService`] rooted at the absolute UTF-8 directory `store_dir`.
///
/// # Safety
///
/// - `store_dir` must be a valid, null-terminated UTF-8 C string pointer.
/// - `out_error` must be either null or a valid, writable pointer to a `*mut c_char`.
/// - The returned handle (when non-null) must eventually be freed with [`manis_service_close`].
/// - Any string written to `*out_error` must be freed with [`manis_string_free`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_service_open(
    store_dir: *const c_char,
    out_error: *mut *mut c_char,
) -> *mut ManisServiceHandle {
    if !out_error.is_null() {
        // SAFETY: `out_error` is non-null and writable per caller safety contract.
        unsafe {
            *out_error = ptr::null_mut();
        }
    }
    if store_dir.is_null() {
        // SAFETY: `out_error` validity is guaranteed by caller contract.
        unsafe {
            write_out_error(out_error, "store_dir pointer must not be null");
        }
        return ptr::null_mut();
    }

    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `store_dir` is non-null and points to a null-terminated C string per contract.
        let raw_dir = unsafe { CStr::from_ptr(store_dir) };
        let path_str = raw_dir
            .to_str()
            .map_err(|_| "store_dir must be valid UTF-8".to_owned())?;
        let service =
            ManisService::open(PathBuf::from(path_str)).map_err(|error| error.to_string())?;
        Ok::<ManisServiceHandle, String>(ManisServiceHandle {
            service: Mutex::new(service),
        })
    }));

    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(message)) => {
            // SAFETY: `out_error` validity is guaranteed by caller contract.
            unsafe {
                write_out_error(out_error, &message);
            }
            ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: `out_error` validity is guaranteed by caller contract.
            unsafe {
                write_out_error(out_error, "manis_service_open panicked unexpectedly");
            }
            ptr::null_mut()
        }
    }
}

/// Dispatches a JSON-encoded `ServiceCommand` against `handle` and returns a newly allocated
/// UTF-8 JSON-encoded `ControlResponse`.
///
/// # Safety
///
/// - `handle` must be a valid handle returned by [`manis_service_open`] and not yet closed.
/// - `command_json` must be a valid, null-terminated UTF-8 C string pointer.
/// - The returned pointer must be freed via [`manis_string_free`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_service_dispatch(
    handle: *mut ManisServiceHandle,
    command_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_handle",
            "service handle must not be null",
        ));
    }
    if command_json.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_command",
            "command_json pointer must not be null",
        ));
    }

    let response = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is non-null and valid per caller contract; interior mutability is
        // synchronized through `Mutex`.
        let service_handle = unsafe { &*handle };
        // SAFETY: `command_json` is non-null and null-terminated per caller contract.
        let Ok(raw_command) = unsafe { CStr::from_ptr(command_json) }.to_str() else {
            return error_response_json("invalid_utf8", "command_json must be valid UTF-8");
        };
        let mut guard = service_handle
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.dispatch_json(raw_command)
    }));

    match response {
        Ok(json) => allocate_c_string(&json),
        Err(_) => allocate_c_string(&error_response_json(
            "internal_panic",
            "manis_service_dispatch panicked unexpectedly",
        )),
    }
}

/// Returns the current monotonic state revision of `handle`, or `0` if `handle` is null.
///
/// # Safety
///
/// - `handle` must be either null or a live handle returned by [`manis_service_open`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_service_revision(handle: *const ManisServiceHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is non-null and valid per caller contract.
        let service_handle = unsafe { &*handle };
        let guard = service_handle
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.revision()
    }))
    .unwrap_or(0)
}

/// Closes and frees a handle previously returned by [`manis_service_open`].
///
/// # Safety
///
/// - `handle` must be either null or a handle returned by [`manis_service_open`] that is no longer
///   referenced by any thread.
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_service_close(handle: *mut ManisServiceHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: `handle` originated from `Box::into_raw` in `manis_service_open` and is uniquely owned.
    unsafe {
        drop(Box::from_raw(handle));
    }
}

/// Opens a full desktop runtime (`ManisService` + single-instance guard + local Control API
/// server + managed Mihomo / proxy / TUN lifecycle).
///
/// # Safety
///
/// - `store_dir_or_null` must be either null or a valid null-terminated UTF-8 C string pointer.
/// - `out_error` must be either null or a valid, writable pointer to a `*mut c_char`.
/// - The returned handle (when non-null) must eventually be freed with [`manis_desktop_close`].
/// - Any string written to `*out_error` must be freed with [`manis_string_free`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_desktop_open(
    store_dir_or_null: *const c_char,
    out_error: *mut *mut c_char,
) -> *mut ManisDesktopHandle {
    if !out_error.is_null() {
        // SAFETY: `out_error` is non-null and writable per caller safety contract.
        unsafe {
            *out_error = ptr::null_mut();
        }
    }

    let result = catch_unwind(AssertUnwindSafe(|| {
        let store_override = if store_dir_or_null.is_null() {
            None
        } else {
            // SAFETY: `store_dir_or_null` is non-null and null-terminated per contract.
            let raw_dir = unsafe { CStr::from_ptr(store_dir_or_null) };
            let path_str = raw_dir
                .to_str()
                .map_err(|_| "store_dir_or_null must be valid UTF-8".to_owned())?;
            if path_str.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(path_str))
            }
        };
        let runtime = DesktopRuntime::open(store_override)?;
        Ok::<ManisDesktopHandle, String>(ManisDesktopHandle { runtime })
    }));

    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(message)) => {
            // SAFETY: `out_error` validity is guaranteed by caller contract.
            unsafe {
                write_out_error(out_error, &message);
            }
            ptr::null_mut()
        }
        Err(_) => {
            // SAFETY: `out_error` validity is guaranteed by caller contract.
            unsafe {
                write_out_error(out_error, "manis_desktop_open panicked unexpectedly");
            }
            ptr::null_mut()
        }
    }
}

/// Dispatches a JSON-encoded `ServiceCommand` against a desktop handle and returns a newly
/// allocated UTF-8 JSON-encoded `ControlResponse`.
///
/// # Safety
///
/// - `handle` must be a valid handle returned by [`manis_desktop_open`] and not yet closed.
/// - `command_json` must be a valid null-terminated UTF-8 C string pointer.
/// - The returned pointer must be freed via [`manis_string_free`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_desktop_dispatch(
    handle: *mut ManisDesktopHandle,
    command_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_handle",
            "desktop handle must not be null",
        ));
    }
    if command_json.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_command",
            "command_json pointer must not be null",
        ));
    }

    let response = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is non-null and valid per caller contract.
        let desktop_handle = unsafe { &*handle };
        // SAFETY: `command_json` is non-null and null-terminated per contract.
        let Ok(raw_command) = unsafe { CStr::from_ptr(command_json) }.to_str() else {
            return error_response_json("invalid_utf8", "command_json must be valid UTF-8");
        };
        desktop_handle.runtime.dispatch_json(raw_command)
    }));

    match response {
        Ok(json) => allocate_c_string(&json),
        Err(_) => allocate_c_string(&error_response_json(
            "internal_panic",
            "manis_desktop_dispatch panicked unexpectedly",
        )),
    }
}

/// Switches the desktop proxy mode (`"off"`, `"system"`, or `"tun"`).
///
/// # Safety
///
/// - `handle` must be a valid handle returned by [`manis_desktop_open`] and not yet closed.
/// - `mode` must be a valid null-terminated UTF-8 C string pointer.
/// - The returned pointer must be freed via [`manis_string_free`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_desktop_set_proxy_mode(
    handle: *mut ManisDesktopHandle,
    mode: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_handle",
            "desktop handle must not be null",
        ));
    }
    if mode.is_null() {
        return allocate_c_string(&error_response_json(
            "invalid_mode",
            "mode pointer must not be null",
        ));
    }

    let response = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is non-null and valid per caller contract.
        let desktop_handle = unsafe { &*handle };
        // SAFETY: `mode` is non-null and null-terminated per contract.
        let Ok(raw_mode) = unsafe { CStr::from_ptr(mode) }.to_str() else {
            return error_response_json("invalid_utf8", "mode must be valid UTF-8");
        };
        match desktop_handle.runtime.set_proxy_mode(raw_mode) {
            Ok((proxy_mode, message)) => serde_json::json!({
                "ok": true,
                "source": "live_daemon",
                "data": {
                    "proxy_mode": proxy_mode,
                    "message": message,
                }
            })
            .to_string(),
            Err(message) => error_response_json("proxy_mode_error", &message),
        }
    }));

    match response {
        Ok(json) => allocate_c_string(&json),
        Err(_) => allocate_c_string(&error_response_json(
            "internal_panic",
            "manis_desktop_set_proxy_mode panicked unexpectedly",
        )),
    }
}

/// Returns true and clears the flag when a secondary desktop launch asked to activate this window.
///
/// # Safety
///
/// - `handle` must be either null or a live handle returned by [`manis_desktop_open`].
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_desktop_take_activation(handle: *const ManisDesktopHandle) -> bool {
    if handle.is_null() {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` is non-null and valid per caller contract.
        let desktop_handle = unsafe { &*handle };
        desktop_handle.runtime.take_activation()
    }))
    .unwrap_or(false)
}

/// Cleanly restores proxy/TUN state, stops the managed kernel and Control API server, and frees
/// `handle`.
///
/// # Safety
///
/// - `handle` must be either null or a handle returned by [`manis_desktop_open`] that is no longer
///   referenced by any thread.
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_desktop_close(handle: *mut ManisDesktopHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: `handle` originated from `Box::into_raw` in `manis_desktop_open` and is uniquely owned.
    unsafe {
        let boxed = Box::from_raw(handle);
        boxed.runtime.shutdown();
    }
}

/// Frees a UTF-8 C string returned by any `manis_*` entrypoint in this crate.
///
/// # Safety
///
/// - `ptr` must be either null or a pointer previously returned by this crate and not yet freed.
#[allow(unsafe_code)]
// SAFETY: Stable C-ABI symbol declared in `include/manis_ffi.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manis_string_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: `ptr` originated from `CString::into_raw` in this crate and has not been freed.
    unsafe {
        drop(CString::from_raw(ptr));
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{CStr, CString};
    use std::fs;
    use std::ptr;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::Value;

    use super::{
        manis_desktop_close, manis_desktop_dispatch, manis_desktop_open,
        manis_desktop_set_proxy_mode, manis_desktop_take_activation, manis_service_close,
        manis_service_dispatch, manis_service_open, manis_service_revision, manis_string_free,
    };

    fn unique_temp_dir(label: &str) -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("manis-ffi-{label}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp store");
        dir
    }

    #[test]
    #[allow(unsafe_code)]
    fn ffi_open_dispatch_revision_and_null_safety() {
        let dir = unique_temp_dir("service");

        // Null handle safety checks.
        // SAFETY: Testing explicit null-pointer contracts.
        unsafe {
            assert_eq!(manis_service_revision(ptr::null()), 0);
            manis_service_close(ptr::null_mut());
            manis_desktop_close(ptr::null_mut());
            assert!(!manis_desktop_take_activation(ptr::null()));
            manis_string_free(ptr::null_mut());
            let err_json_ptr = manis_service_dispatch(ptr::null_mut(), ptr::null());
            assert!(!err_json_ptr.is_null());
            let err_json: Value =
                serde_json::from_str(CStr::from_ptr(err_json_ptr).to_str().expect("valid utf8"))
                    .expect("valid json");
            assert_eq!(err_json["ok"], Value::Bool(false));
            manis_string_free(err_json_ptr);
        }

        let dir_c = CString::new(dir.to_string_lossy().as_ref()).expect("cstring");
        let mut out_err = ptr::null_mut();

        // SAFETY: Valid C strings and handle lifecycle verified end-to-end.
        unsafe {
            let handle = manis_service_open(dir_c.as_ptr(), &raw mut out_err);
            assert!(!handle.is_null());
            assert!(out_err.is_null());
            let rev0 = manis_service_revision(handle);
            assert_eq!(rev0, 1);

            let upsert_cmd = CString::new(
                r#"{"command":"upsert_manual_rule","params":{"conditions":[{"kind":"host-suffix","parameter":"openai.com"}],"target":"DIRECT","enabled":true}}"#,
            )
            .expect("upsert cstring");
            let resp_ptr = manis_service_dispatch(handle, upsert_cmd.as_ptr());
            let resp: Value =
                serde_json::from_str(CStr::from_ptr(resp_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(resp["ok"], Value::Bool(true));
            manis_string_free(resp_ptr);

            assert!(manis_service_revision(handle) > rev0);

            let explain_cmd = CString::new(
                r#"{"command":"control","params":{"method":"explain","params":{"target":"api.openai.com"}}}"#,
            )
            .expect("explain cstring");
            let explain_ptr = manis_service_dispatch(handle, explain_cmd.as_ptr());
            let explain: Value =
                serde_json::from_str(CStr::from_ptr(explain_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(explain["ok"], Value::Bool(true));
            assert_eq!(
                explain["data"]["target_policy"],
                Value::String("DIRECT".to_owned())
            );
            manis_string_free(explain_ptr);

            manis_service_close(handle);
        }

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }

    #[test]
    #[allow(unsafe_code)]
    fn ffi_desktop_open_dispatch_and_close() {
        let dir = unique_temp_dir("desktop");
        let dir_c = CString::new(dir.to_string_lossy().as_ref()).expect("cstring");
        let mut out_err = ptr::null_mut();

        // SAFETY: Valid isolated temp directory and handle lifecycle.
        unsafe {
            let handle = manis_desktop_open(dir_c.as_ptr(), &raw mut out_err);
            assert!(!handle.is_null());
            assert!(out_err.is_null());
            assert!(!manis_desktop_take_activation(handle));

            let snap_cmd = CString::new(r#"{"command":"get_snapshot"}"#).expect("snap cstring");
            let snap_ptr = manis_desktop_dispatch(handle, snap_cmd.as_ptr());
            let snap: Value =
                serde_json::from_str(CStr::from_ptr(snap_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(snap["ok"], Value::Bool(true));
            assert!(snap["data"]["status"].is_object());
            manis_string_free(snap_ptr);

            // Setting mode to "off" is a safe no-op that never touches host network state.
            let off_c = CString::new("off").expect("off");
            let mode_ptr = manis_desktop_set_proxy_mode(handle, off_c.as_ptr());
            let mode_val: Value =
                serde_json::from_str(CStr::from_ptr(mode_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(mode_val["ok"], Value::Bool(true));
            assert_eq!(
                mode_val["data"]["proxy_mode"],
                Value::String("off".to_owned())
            );
            manis_string_free(mode_ptr);

            // Invalid mode returns a clean structured error.
            let bad_c = CString::new("bogus").expect("bad");
            let bad_ptr = manis_desktop_set_proxy_mode(handle, bad_c.as_ptr());
            let bad_val: Value =
                serde_json::from_str(CStr::from_ptr(bad_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(bad_val["ok"], Value::Bool(false));
            manis_string_free(bad_ptr);

            // Disconnected latency benchmark returns structured error without hanging.
            let bench_cmd = CString::new(
                r#"{"command":"desktop_test_group_latency","params":{"group_name":"Proxy","candidates":["HK-01"]}}"#,
            )
            .expect("bench cstring");
            let bench_ptr = manis_desktop_dispatch(handle, bench_cmd.as_ptr());
            let bench_val: Value =
                serde_json::from_str(CStr::from_ptr(bench_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(bench_val["ok"], Value::Bool(false));
            assert_eq!(
                bench_val["error"]["code"],
                Value::String("controller_disconnected".to_owned())
            );
            manis_string_free(bench_ptr);

            // Resetting Tailscale device state in an isolated directory succeeds cleanly.
            let reset_cmd =
                CString::new(r#"{"command":"desktop_reset_tailscale_state"}"#).expect("reset");
            let reset_ptr = manis_desktop_dispatch(handle, reset_cmd.as_ptr());
            let reset_val: Value =
                serde_json::from_str(CStr::from_ptr(reset_ptr).to_str().expect("utf8"))
                    .expect("json");
            assert_eq!(reset_val["ok"], Value::Bool(true));
            assert_eq!(reset_val["data"]["reset"], Value::Bool(true));
            manis_string_free(reset_ptr);

            manis_desktop_close(handle);
        }

        fs::remove_dir_all(&dir).expect("cleanup temp store");
    }
}
