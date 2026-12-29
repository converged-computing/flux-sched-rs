//! Rust bindings for [Fluxion](https://github.com/flux-framework/flux-sched),
//! the graph-based scheduler of the Flux Framework.
//!
//! The bindings wrap `reapi_cli`, the C interface that
//! [fluxion-go](https://github.com/flux-framework/fluxion-go) also uses. It
//! keeps a resource graph in memory and matches jobspecs against it, and it
//! needs no running Flux instance.
//!
//! ```no_run
//! use flux_sched_rs::{Context, MatchOp};
//!
//! # fn main() -> Result<(), flux_sched_rs::Error> {
//! # let (graph, jobspec) = (String::new(), String::new());
//! // A resource graph in JGF and a Flux jobspec, both as text.
//! let options = r#"{"load_format": "jgf", "matcher_policy": "low"}"#;
//! let mut fluxion = Context::new(&graph, options)?;
//!
//! if let Some(found) = fluxion.match_jobspec(MatchOp::Allocate, &jobspec)? {
//!     println!("job {} got {}", found.jobid, found.resources);
//!     fluxion.cancel(found.jobid)?;
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # Building
//!
//! You need flux-sched installed. The build looks for `libreapi_cli.so` in
//! the directory named by `FLUX_SCHED_LIB_DIR`, then in
//! `/opt/flux-sched/resource/reapi/bindings`, and otherwise leaves it to the
//! linker. Your program has to find the library at run time too, through a
//! run path or `LD_LIBRARY_PATH`.
//!
//! # Two things to know about Fluxion
//!
//! * It keeps one table of resource type names for the whole process and
//!   closes it when the first graph is loaded. Later graphs can only use the
//!   type names (`node`, `core`, ...) seen by then.
//! * It is not documented as safe to call from several threads, so every
//!   call here takes one process-wide lock. Contexts can move between
//!   threads, but two calls never run at once.

#[allow(dead_code)]
mod sys;

use std::ffi::{c_void, CStr, CString};
use std::fmt;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, MutexGuard};

/// Held for the length of every call into Fluxion.
static FLUXION: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    // The lock guards no data of ours, so one poisoned by a panic elsewhere
    // is still good.
    FLUXION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A failed call into Fluxion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The call that failed.
    pub call: &'static str,
    /// What Fluxion returned.
    pub code: i32,
    /// `errno` after the call, or 0.
    pub errno: i32,
    /// Fluxion's own account of it, which may be empty.
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} returned {}", self.call, self.code)?;
        if self.errno != 0 {
            let os = std::io::Error::from_raw_os_error(self.errno);
            write!(f, " ({os})")?;
        }
        let message = self.message.trim();
        if !message.is_empty() {
            write!(f, ": {message}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

/// What a match does with the resources it finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOp {
    /// Allocate the resources now, or find nothing.
    Allocate,
    /// Allocate now. If nothing is free, check whether the jobspec could
    /// ever be satisfied: the match is `None` if it could, and an error with
    /// `errno` `ENODEV` if it could not.
    AllocateWithSatisfiability,
    /// Allocate now, or reserve the earliest time the resources are free.
    AllocateOrElseReserve,
    /// Find the resources and leave them free. The match has no job id that
    /// can be cancelled.
    WithoutAllocating,
    /// As `WithoutAllocating`, and the match may be in the future.
    WithoutAllocatingFuture,
}

impl MatchOp {
    fn raw(self) -> sys::MatchOpT {
        match self {
            MatchOp::Allocate => sys::MATCH_ALLOCATE,
            MatchOp::AllocateWithSatisfiability => sys::MATCH_ALLOCATE_W_SATISFIABILITY,
            MatchOp::AllocateOrElseReserve => sys::MATCH_ALLOCATE_ORELSE_RESERVE,
            MatchOp::WithoutAllocating => sys::MATCH_WITHOUT_ALLOCATING,
            MatchOp::WithoutAllocatingFuture => sys::MATCH_WITHOUT_ALLOCATING_FUTURE,
        }
    }
}

/// The resources a jobspec was matched to.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// The id Fluxion gave the job, to cancel it by. A match that allocates
    /// nothing has no job, and the id is `u64::MAX`.
    pub jobid: u64,
    /// The matched resources, in the `match_format` the context was created
    /// with.
    pub resources: String,
    /// True if the resources are reserved for later and not allocated now.
    pub reserved: bool,
    /// When the job starts: 0 if allocated now, the reserved time if not.
    pub at: i64,
    /// Seconds Fluxion spent on the match.
    pub overhead: f64,
}

/// A resource graph loaded into Fluxion, with the allocations made on it.
pub struct Context {
    ctx: NonNull<sys::ReapiCliCtx>,
}

// A context is only reached through `&mut self` or under the process lock,
// and Fluxion does not tie it to the thread that made it.
unsafe impl Send for Context {}

impl Context {
    /// Loads a resource graph.
    ///
    /// `options` is a JSON object of Fluxion's options, for example
    /// `{"load_format": "jgf", "matcher_policy": "low"}`. An empty string or
    /// `{}` takes Fluxion's defaults, which read the graph as GRUG, so a
    /// graph in JGF needs `"load_format": "jgf"`.
    pub fn new(graph: &str, options: &str) -> Result<Context, Error> {
        let graph = c_string("reapi_cli_initialize", graph)?;
        let options = if options.trim().is_empty() {
            "{}"
        } else {
            options
        };
        let options = c_string("reapi_cli_initialize", options)?;

        let fluxion = lock();
        let ctx = NonNull::new(unsafe { sys::reapi_cli_new() }).ok_or(Error {
            call: "reapi_cli_new",
            code: -1,
            errno: last_errno(),
            message: String::new(),
        })?;
        let context = Context { ctx };
        // Fluxion keeps part of its error text for the whole process; what
        // an earlier call left there is not this call's.
        unsafe { sys::reapi_cli_clear_err_msg(ctx.as_ptr()) };
        clear_errno();
        let code =
            unsafe { sys::reapi_cli_initialize(ctx.as_ptr(), graph.as_ptr(), options.as_ptr()) };
        let result = match code {
            0 => Ok(()),
            _ => Err(context.error("reapi_cli_initialize", code)),
        };
        // Dropping a context takes the lock, so the lock is given up before
        // a half-made context is dropped.
        drop(fluxion);
        result.map(|()| context)
    }

    /// Copies the graph and every allocation on it. The copy is independent:
    /// what is matched or cancelled on one is not seen by the other.
    pub fn try_clone(&self) -> Result<Context, Error> {
        let _fluxion = lock();
        unsafe { sys::reapi_cli_clear_err_msg(self.ctx.as_ptr()) };
        clear_errno();
        let copy = unsafe { sys::reapi_cli_clone(self.ctx.as_ptr()) };
        match NonNull::new(copy) {
            Some(ctx) => Ok(Context { ctx }),
            None => Err(self.error("reapi_cli_clone", -1)),
        }
    }

    /// Matches a jobspec to resources.
    ///
    /// Returns `None` when no resources match now. [`MatchOp::Allocate`]
    /// does not say why: the resources may be in use, or the graph may not
    /// have them at all (see [`Context::satisfiable`]).
    pub fn match_jobspec(&mut self, op: MatchOp, jobspec: &str) -> Result<Option<Match>, Error> {
        let jobspec = c_string("reapi_cli_match", jobspec)?;
        let mut jobid: u64 = 0;
        let mut reserved = false;
        let mut resources: *mut std::os::raw::c_char = ptr::null_mut();
        let mut at: i64 = 0;
        let mut overhead: f64 = 0.0;

        let _fluxion = lock();
        unsafe { sys::reapi_cli_clear_err_msg(self.ctx.as_ptr()) };
        clear_errno();
        let code = unsafe {
            sys::reapi_cli_match(
                self.ctx.as_ptr(),
                op.raw(),
                jobspec.as_ptr(),
                &mut jobid,
                &mut reserved,
                &mut resources,
                &mut at,
                &mut overhead,
            )
        };
        // The resources are a C string that is ours to free.
        let resources = take_string(resources);

        if code != 0 {
            let error = self.error("reapi_cli_match", code);
            // Fluxion reports "nothing matches now" as a failure with EBUSY.
            if error.errno == libc_errno::EBUSY {
                return Ok(None);
            }
            return Err(error);
        }
        match resources {
            Some(resources) if !resources.is_empty() => Ok(Some(Match {
                jobid,
                resources,
                reserved,
                at,
                overhead,
            })),
            _ => Ok(None),
        }
    }

    /// Says whether the jobspec could be satisfied by the graph if all of it
    /// were free. Nothing is allocated.
    pub fn satisfiable(&mut self, jobspec: &str) -> Result<bool, Error> {
        let jobspec = c_string("reapi_cli_match_satisfy", jobspec)?;
        let mut overhead: f64 = 0.0;

        let _fluxion = lock();
        unsafe { sys::reapi_cli_clear_err_msg(self.ctx.as_ptr()) };
        clear_errno();
        let code = unsafe {
            sys::reapi_cli_match_satisfy(self.ctx.as_ptr(), jobspec.as_ptr(), &mut overhead)
        };
        match code {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(self.error("reapi_cli_match_satisfy", code)),
        }
    }

    /// Frees the allocation or reservation of a job. A job id that is not
    /// known is an error.
    pub fn cancel(&mut self, jobid: u64) -> Result<(), Error> {
        let _fluxion = lock();
        unsafe { sys::reapi_cli_clear_err_msg(self.ctx.as_ptr()) };
        clear_errno();
        let code = unsafe { sys::reapi_cli_cancel(self.ctx.as_ptr(), jobid, false) };
        if code != 0 {
            return Err(self.error("reapi_cli_cancel", code));
        }
        Ok(())
    }

    // The error of a call that has just failed. The caller holds the lock.
    fn error(&self, call: &'static str, code: i32) -> Error {
        let errno = last_errno();
        let message =
            take_string(unsafe { sys::reapi_cli_get_err_msg(self.ctx.as_ptr()) as *mut _ })
                .unwrap_or_default();
        Error {
            call,
            code,
            errno,
            message,
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let _fluxion = lock();
        unsafe { sys::reapi_cli_destroy(self.ctx.as_ptr()) };
    }
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context").finish_non_exhaustive()
    }
}

// Text as a C string. Text with a NUL byte in it cannot be one.
fn c_string(call: &'static str, text: &str) -> Result<CString, Error> {
    CString::new(text).map_err(|_| Error {
        call,
        code: -1,
        errno: libc_errno::EINVAL,
        message: "the text has a NUL byte in it".to_string(),
    })
}

// Copies a C string that Fluxion allocated and frees it. None for null.
fn take_string(text: *mut std::os::raw::c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let copy = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    unsafe { sys::free(text as *mut c_void) };
    Some(copy)
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn clear_errno() {
    unsafe { *errno_location() = 0 };
}

#[cfg(target_os = "linux")]
unsafe fn errno_location() -> *mut i32 {
    extern "C" {
        fn __errno_location() -> *mut i32;
    }
    __errno_location()
}

#[cfg(any(target_os = "illumos", target_os = "solaris"))]
unsafe fn errno_location() -> *mut i32 {
    extern "C" {
        fn ___errno() -> *mut i32;
    }
    ___errno()
}

#[cfg(target_os = "macos")]
unsafe fn errno_location() -> *mut i32 {
    extern "C" {
        fn __error() -> *mut i32;
    }
    __error()
}

/// The `errno` values the crate reads. They are the same on Linux, illumos
/// and macOS.
mod libc_errno {
    pub const EBUSY: i32 = 16;
    pub const EINVAL: i32 = 22;
}
