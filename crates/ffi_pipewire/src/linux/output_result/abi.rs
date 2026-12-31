//! The structures of the library that the callbacks and the stream use, checked against their size.

use std::ffi::{c_char, c_int, c_void};
use std::mem;

use super::types::TimeOutput;

#[repr(C)]
pub(super) struct Chunk {
    pub(super) offset: u32,
    pub(super) size: u32,
    pub(super) stride: i32,
    pub(super) flags: i32,
}
#[repr(C)]
pub(super) struct Dataset {
    pub(super) value_type: u32,
    pub(super) flags: u32,
    pub(super) fd: i64,
    pub(super) mapoffset: u32,
    pub(super) maxsize: u32,
    pub(super) data: *mut c_void,
    pub(super) chunk: *mut Chunk,
}
#[repr(C)]
pub(super) struct BufferSpa {
    pub(super) n_goals: u32,
    pub(super) n_datas: u32,
    pub(super) goals: *mut c_void,
    pub(super) datas: *mut Dataset,
}
#[repr(C)]
pub(super) struct BufferPw {
    pub(super) buffer: *mut BufferSpa,
    pub(super) user_data: *mut c_void,
    pub(super) size: u64,
    pub(super) requested: u64,
    pub(super) time: u64,
}
#[repr(C)]
pub(super) struct Pod {
    pub(super) size: u32,
    pub(super) value_type: u32,
}
#[repr(C)]
pub(super) struct Events {
    pub(super) version: u32,
    pub(super) destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) state_changed:
        Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    pub(super) control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    pub(super) io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    pub(super) param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const Pod)>,
    pub(super) add_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut BufferPw)>,
    pub(super) remove_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut BufferPw)>,
    pub(super) process: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) drained: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) command: Option<unsafe extern "C" fn(*mut c_void, *const c_void)>,
    pub(super) trigger_done: Option<unsafe extern "C" fn(*mut c_void)>,
}
// Opaque pointers: no SPA table is read from Rust.
pub(super) type LoopPw = c_void;

#[repr(C)]
pub(super) struct HookSpa {
    pub(super) link: [*mut c_void; 2],
    pub(super) funcs: *const c_void,
    pub(super) data: *mut c_void,
    pub(super) removed: *const c_void,
    pub(super) priv_: *mut c_void,
}

// SAFETY: The C bridge receives a stable Context with a matching callback prefix until join and destruction.
unsafe extern "C" {
    pub(super) fn blindtext_bridge_process(data: *mut c_void);
}

// LP64 expectations; check against the C probes on each architecture and version.
const _: () = {
    assert!(mem::size_of::<TimeOutput>() == 64);
    assert!(mem::offset_of!(TimeOutput, now) == 0);
    assert!(mem::offset_of!(TimeOutput, rate_num) == 8);
    assert!(mem::offset_of!(TimeOutput, rate_denom) == 12);
    assert!(mem::offset_of!(TimeOutput, ticks) == 16);
    assert!(mem::offset_of!(TimeOutput, delay) == 24);
    assert!(mem::offset_of!(TimeOutput, queued) == 32);
    assert!(mem::offset_of!(TimeOutput, buffered) == 40);
    assert!(mem::offset_of!(TimeOutput, queued_buffers) == 48);
    assert!(mem::offset_of!(TimeOutput, avail_buffers) == 52);
    assert!(mem::offset_of!(TimeOutput, size) == 56);
    assert!(mem::size_of::<Events>() == 96);
    assert!(mem::offset_of!(Events, process) == 64);
    assert!(mem::size_of::<BufferPw>() == 40);
    assert!(mem::offset_of!(BufferPw, requested) == 24);
    assert!(mem::size_of::<BufferSpa>() == 24);
    assert!(mem::size_of::<Dataset>() == 40);
    assert!(mem::offset_of!(Dataset, data) == 24);
    assert!(mem::size_of::<Chunk>() == 16);
    assert!(mem::offset_of!(Events, version) == 0);
    assert!(mem::offset_of!(Events, destroy) == 8);
    assert!(mem::offset_of!(Events, state_changed) == 16);
    assert!(mem::offset_of!(Events, control_info) == 24);
    assert!(mem::offset_of!(Events, io_changed) == 32);
    assert!(mem::offset_of!(Events, param_changed) == 40);
    assert!(mem::offset_of!(Events, add_buffer) == 48);
    assert!(mem::offset_of!(Events, remove_buffer) == 56);
    assert!(mem::offset_of!(Events, drained) == 72);
    assert!(mem::offset_of!(Events, command) == 80);
    assert!(mem::offset_of!(Events, trigger_done) == 88);
    assert!(mem::offset_of!(BufferPw, buffer) == 0);
    assert!(mem::offset_of!(BufferPw, user_data) == 8);
    assert!(mem::offset_of!(BufferPw, size) == 16);
    assert!(mem::offset_of!(BufferPw, time) == 32);
    assert!(mem::offset_of!(BufferSpa, n_goals) == 0);
    assert!(mem::offset_of!(BufferSpa, n_datas) == 4);
    assert!(mem::offset_of!(BufferSpa, goals) == 8);
    assert!(mem::offset_of!(BufferSpa, datas) == 16);
    assert!(mem::offset_of!(Dataset, value_type) == 0);
    assert!(mem::offset_of!(Dataset, flags) == 4);
    assert!(mem::offset_of!(Dataset, fd) == 8);
    assert!(mem::offset_of!(Dataset, mapoffset) == 16);
    assert!(mem::offset_of!(Dataset, maxsize) == 20);
    assert!(mem::offset_of!(Dataset, chunk) == 32);
    assert!(mem::offset_of!(Chunk, offset) == 0);
    assert!(mem::offset_of!(Chunk, size) == 4);
    assert!(mem::offset_of!(Chunk, stride) == 8);
    assert!(mem::offset_of!(Chunk, flags) == 12);
    assert!(mem::size_of::<Pod>() == 8);
    assert!(mem::offset_of!(Pod, size) == 0);
    assert!(mem::offset_of!(Pod, value_type) == 4);
    assert!(mem::offset_of!(HookSpa, link) == 0);
    assert!(mem::offset_of!(HookSpa, data) == 24);
    assert!(mem::offset_of!(HookSpa, removed) == 32);
    assert!(mem::offset_of!(HookSpa, priv_) == 40);
    assert!(mem::size_of::<HookSpa>() == 48);
    assert!(mem::offset_of!(HookSpa, funcs) == 16);
};
