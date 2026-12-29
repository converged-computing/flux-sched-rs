//! The C interface of Fluxion's `reapi_cli`, as declared in
//! `resource/reapi/bindings/c/reapi_cli.h` of flux-sched.
//!
//! Only the calls the safe interface uses are declared.

use std::os::raw::{c_char, c_double, c_int, c_uint};

/// `reapi_cli_ctx_t`, which is opaque.
#[repr(C)]
pub struct ReapiCliCtx {
    _private: [u8; 0],
}

/// `match_op_t` of `resource/policies/base/match_op.h`.
pub type MatchOpT = c_uint;
pub const MATCH_ALLOCATE: MatchOpT = 1;
pub const MATCH_ALLOCATE_W_SATISFIABILITY: MatchOpT = 2;
pub const MATCH_ALLOCATE_ORELSE_RESERVE: MatchOpT = 3;
pub const MATCH_SATISFIABILITY: MatchOpT = 4;
pub const MATCH_WITHOUT_ALLOCATING: MatchOpT = 5;
pub const MATCH_WITHOUT_ALLOCATING_FUTURE: MatchOpT = 6;

extern "C" {
    pub fn reapi_cli_new() -> *mut ReapiCliCtx;
    pub fn reapi_cli_clone(ctx: *mut ReapiCliCtx) -> *mut ReapiCliCtx;
    pub fn reapi_cli_destroy(ctx: *mut ReapiCliCtx);
    pub fn reapi_cli_initialize(
        ctx: *mut ReapiCliCtx,
        rgraph: *const c_char,
        options: *const c_char,
    ) -> c_int;
    pub fn reapi_cli_match(
        ctx: *mut ReapiCliCtx,
        match_op: MatchOpT,
        jobspec: *const c_char,
        jobid: *mut u64,
        reserved: *mut bool,
        r: *mut *mut c_char,
        at: *mut i64,
        ov: *mut c_double,
    ) -> c_int;
    pub fn reapi_cli_match_satisfy(
        ctx: *mut ReapiCliCtx,
        jobspec: *const c_char,
        ov: *mut c_double,
    ) -> c_int;
    pub fn reapi_cli_cancel(ctx: *mut ReapiCliCtx, jobid: u64, noent_ok: bool) -> c_int;
    pub fn reapi_cli_get_err_msg(ctx: *mut ReapiCliCtx) -> *const c_char;
    pub fn reapi_cli_clear_err_msg(ctx: *mut ReapiCliCtx);
}

extern "C" {
    pub fn free(ptr: *mut std::ffi::c_void);
}
