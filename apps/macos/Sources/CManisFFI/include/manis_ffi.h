#ifndef MANIS_FFI_H
#define MANIS_FFI_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque thread-safe handle owning a headless ManisService instance (iOS / embedded). */
typedef struct ManisServiceHandle ManisServiceHandle;

/**
 * Opaque thread-safe handle owning a full desktop runtime:
 * ManisService + single-instance guard + local Control API server + Mihomo / Proxy / TUN lifecycle.
 */
typedef struct ManisDesktopHandle ManisDesktopHandle;

/**
 * Checks process arguments and runs the headless Agent CLI / stdio MCP server if a subcommand
 * or CLI flag was passed.
 *
 * Returns:
 * - `-1` when no CLI subcommand was supplied and the native GUI should launch normally.
 * - `>= 0` exit code (`0`, `1`, or `2`) when the CLI or MCP server executed and the process
 *   should exit immediately with that status code.
 */
int32_t manis_try_run_cli(void);

/**
 * Opens a ManisService rooted at the absolute UTF-8 directory `store_dir`.
 *
 * Returns a heap-allocated handle on success, or NULL on error.
 * If `out_error` is non-NULL and this function returns NULL, `*out_error` is set
 * to a newly allocated UTF-8 error string that MUST be freed with `manis_string_free`.
 */
ManisServiceHandle *manis_service_open(const char *store_dir, char **out_error);

/**
 * Dispatches one JSON-encoded `ServiceCommand` against `handle` and returns a newly
 * allocated UTF-8 JSON-encoded `ControlResponse`.
 *
 * The returned string MUST be freed with `manis_string_free`.
 */
char *manis_service_dispatch(ManisServiceHandle *handle, const char *command_json);

/**
 * Returns the current monotonic state revision of `handle`, or 0 if `handle` is NULL.
 */
uint64_t manis_service_revision(const ManisServiceHandle *handle);

/**
 * Closes and frees a handle previously returned by `manis_service_open`.
 * Passing NULL is a safe no-op.
 */
void manis_service_close(ManisServiceHandle *handle);

/**
 * Opens a full desktop runtime.
 *
 * When `store_dir_or_null` is NULL, honors `MANIS_STORE_DIR` (if absolute) or claims the
 * application single-instance lock and uses the platform default Manis configuration directory.
 * If another desktop instance already owns the lock, returns NULL and sets `*out_error` to
 * `"secondary_instance"`.
 *
 * Starts the local same-user Control API Unix-socket server backed directly by the live service.
 * The returned handle MUST eventually be closed with `manis_desktop_close`.
 */
ManisDesktopHandle *manis_desktop_open(const char *store_dir_or_null, char **out_error);

/**
 * Dispatches one JSON-encoded `ServiceCommand` against a desktop handle and returns a newly
 * allocated UTF-8 JSON-encoded `ControlResponse`.
 *
 * The returned string MUST be freed with `manis_string_free`.
 */
char *manis_desktop_dispatch(ManisDesktopHandle *handle, const char *command_json);

/**
 * Switches desktop proxy mode (`"off"`, `"system"`, or `"tun"`), starting or stopping the managed
 * Mihomo kernel and unprivileged system proxy / privileged helper TUN DNS session safely.
 *
 * Returns a newly allocated UTF-8 JSON-encoded `ControlResponse` that MUST be freed with
 * `manis_string_free`.
 */
char *manis_desktop_set_proxy_mode(ManisDesktopHandle *handle, const char *mode);

/**
 * Consumes and returns true if a secondary launch requested activating this desktop window.
 * Returns false if `handle` is NULL or no activation request is pending.
 */
bool manis_desktop_take_activation(const ManisDesktopHandle *handle);

/**
 * Cleanly restores system proxy / TUN DNS, stops the managed kernel, stops the Control API
 * server, releases the single-instance lock, and frees `handle`.
 * Passing NULL is a safe no-op.
 */
void manis_desktop_close(ManisDesktopHandle *handle);

/**
 * Frees a UTF-8 C string previously returned by any `manis_*` function in this header.
 * Passing NULL is a safe no-op.
 */
void manis_string_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* MANIS_FFI_H */
