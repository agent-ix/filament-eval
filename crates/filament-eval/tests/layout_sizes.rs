// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shipped inline layout contract from QSL-4890.

use core::mem::size_of;

use filament_eval::{interp::InterpTask, Evaluation};
use filament_exact::Value;
use ix_trace_rs::trace;

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
const VALUE_BYTES: usize = 128;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
const SLOT_BYTES: usize = 128;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
const TASK_BYTES: usize = 160;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
const EVALUATION_BYTES: usize = 224;

#[cfg(target_arch = "arm")]
const VALUE_BYTES: usize = 64;
#[cfg(target_arch = "arm")]
const SLOT_BYTES: usize = 64;
#[cfg(target_arch = "arm")]
const TASK_BYTES: usize = 80;
#[cfg(target_arch = "arm")]
const EVALUATION_BYTES: usize = 112;

#[trace("FR-015-AC-17")]
#[test]
fn published_inline_value_task_and_stop_sizes_match_target() {
    assert_eq!(size_of::<Value>(), VALUE_BYTES);
    assert_eq!(size_of::<Option<Value>>(), SLOT_BYTES);
    assert_eq!(size_of::<InterpTask>(), TASK_BYTES);
    assert_eq!(size_of::<Evaluation>(), EVALUATION_BYTES);
}
