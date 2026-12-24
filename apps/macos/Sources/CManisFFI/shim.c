#include "manis_ffi.h"

/* Empty translation unit so SwiftPM compiles CManisFFI as a valid C target linked against libmanis_ffi.a. */
int manis_c_ffi_shim_anchor(void) {
    return 0;
}
