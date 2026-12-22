// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): pending storage held under a bound.
//!
//! Each test finds the least bound under which the application completes,
//! then requires a stop one byte below it that names the need as
//! `bound + 1`, and no live bytes left afterwards.

#[path = "support_family/collections.rs"]
mod collections;
#[path = "support_family/numeric.rs"]
mod numeric;
mod support;
#[path = "support/term.rs"]
mod term;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use filament_checked::NodeKind;
use filament_checked::node::Arithmetic;
use filament_eval::{
    Admission, Body, BodyFactory, BodyFailure, CallFailure, Evaluation, Exec, FamilyOutcome,
    LiveContext, Progress, Registry, Resume, SessionLimits, Signature, StorageLimits, Transition,
};
use filament_exact::{
    ArithmeticOperator, CollectionKind, Needed, Outcome, PhysicalStop, RoundingMode, Stop,
    StorageClass, Value, ValueType,
};
use filament_semantic_value::loss::LocatedLoss;
use ix_trace_rs::trace;
use support::{NO_ORIGINS, Toy, bounds, count, int, recursive_undefined};

/// Run `count(depth)` with `pending_bytes` of pending storage; the result and
/// the pending bytes still live afterwards.
fn run(pending_bytes: u64, depth: u64) -> (Result<Evaluation, CallFailure>, u64) {
    let b = bounds();
    let mut exec = filament_eval::Exec::new(
        &b,
        &NO_ORIGINS,
        StorageLimits {
            pending_bytes,
            ..StorageLimits::default()
        },
    );
    let mut registry = Registry::new(Toy::default());
    let result = registry
        .begin_call(
            count(),
            vec![int(depth)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    (result, exec.pending().live())
}

fn completed(result: &Result<Evaluation, CallFailure>) -> bool {
    matches!(
        result,
        Ok(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Completed(_)),
            ..
        })
    )
}

/// The least bound at which `count(depth)` completes.
fn need(depth: u64) -> u64 {
    let (mut low, mut high) = (0_u64, 1 << 24);
    assert!(completed(&run(high, depth).0), "completes when roomy");
    while low < high {
        let middle = low + (high - low) / 2;
        if completed(&run(middle, depth).0) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn pending_denial(result: &Result<Evaluation, CallFailure>) -> (u64, Needed) {
    match result {
        Ok(Evaluation {
            outcome:
                FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Physical(
                    PhysicalStop::WorkspaceLimit {
                        class: StorageClass::Pending,
                        bound,
                        requested,
                    },
                ))),
            ..
        }) => (*bound, *requested),
        other => panic!("expected a pending-storage stop, got {other:?}"),
    }
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn suspended_tasks_complete_at_the_need_and_stop_one_byte_below() {
    let depth = 24;
    let bound = need(depth);
    let (at, live) = run(bound, depth);
    assert!(completed(&at));
    assert_eq!(live, 0, "no live bytes after completion");
    let (below, live) = run(bound - 1, depth);
    assert_eq!(
        pending_denial(&below),
        (bound - 1, Needed::Exact(bound)),
        "requested is bound + 1"
    );
    assert_eq!(live, 0, "no live bytes after a stop");
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_stop_by_an_undefined_body_leaves_no_live_bytes() {
    let b = bounds();
    let mut exec = support::exec(&b);
    let mut registry = Registry::new(Toy::default());
    let result = registry
        .begin_call(
            recursive_undefined(),
            vec![int(6)],
            SessionLimits::default(),
            &(),
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    assert!(result.is_ok());
    assert_eq!(exec.pending().live(), 0);
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_dropped_mid_run_session_leaves_no_live_bytes() {
    let b = bounds();
    let mut exec = support::exec(&b);
    let mut registry = Registry::new(Toy::default());
    {
        let mut session = registry
            .begin_call(
                count(),
                vec![int(8)],
                SessionLimits::default(),
                &(),
                &mut exec,
            )
            .expect("admitted");
        for _ in 0..6 {
            match session.step() {
                filament_eval::Progress::Runnable(next) => session = next,
                filament_eval::Progress::Terminal(_) => panic!("outlives six steps"),
            }
        }
        drop(session);
    }
    assert_eq!(exec.pending().live(), 0);
}

// ---- interpreted frames: pending operands, loss lists and failures ----------

type Run = Result<Evaluation, CallFailure>;

/// Apply `callable` of `package` with `pending_bytes` of pending storage; the
/// result and the pending bytes still live afterwards.
fn run_package(package: &term::Package, pending_bytes: u64) -> (Run, u64) {
    let b = term::bounds();
    let mut exec = Exec::new(
        &b,
        &term::NO_ORIGINS,
        StorageLimits {
            pending_bytes,
            ..StorageLimits::default()
        },
    );
    let result = term::call_with(package, &term::key(1), Vec::new(), &mut exec);
    (result, exec.pending().live())
}

/// Find the least pending bound under which `run` completes, require a located
/// pending-storage stop one byte below it that names the need as `bound + 1`,
/// and no live bytes after either run. Returns the need and the completed
/// evaluation at the need.
fn measure_need(run: impl Fn(u64) -> (Run, u64)) -> (u64, Evaluation) {
    let (mut low, mut high) = (0_u64, 1 << 24);
    assert!(completed(&run(high).0), "completes when roomy");
    while low < high {
        let middle = low + (high - low) / 2;
        if completed(&run(middle).0) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let need = low;
    assert!(need > 0, "the run holds pending storage");

    let (at, live) = run(need);
    assert!(completed(&at), "completes at the need");
    assert_eq!(live, 0, "no live bytes after completion");

    let (below, live) = run(need - 1);
    assert_eq!(
        pending_denial(&below),
        (need - 1, Needed::Exact(need)),
        "requested is bound + 1"
    );
    let stopped = below.expect("a denial is an evaluation, not a call failure");
    assert!(
        stopped.location.is_some(),
        "the denial is located at a node"
    );
    let record = stopped
        .stop
        .as_ref()
        .expect("a denial carries a stop record");
    assert!(
        record.steps.expect("a denial records its dispatch") >= 1,
        "the denial belongs to a dispatch"
    );
    assert_eq!(live, 0, "no live bytes after a stop");
    (need, at.expect("completed"))
}

/// `wide() = size([1, 1, ..., 1])` over `width` operands: one interpreted
/// frame whose value stack holds every operand before the sequence is formed.
fn wide_package(width: usize) -> term::Package {
    let mut body = term::Body::new();
    let elements = (0..width).map(|_| body.int(1)).collect();
    let sequence = collections::literal(&mut body, CollectionKind::Sequence, None, elements);
    collections::size(&mut body, sequence);
    term::Package::new(vec![term::function(
        term::key(1),
        "wide",
        Vec::new(),
        ValueType::Integer,
        body.finish(),
    )])
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn pending_operands_complete_at_the_need_and_stop_one_byte_below() {
    let (narrow, _) = measure_need(|bytes| run_package(&wide_package(16), bytes));
    let (wide, evaluation) = measure_need(|bytes| run_package(&wide_package(64), bytes));
    assert_eq!(term::completed_int(&evaluation), Some(term::big(64)));
    // The extra operands are held on the value stack, so the need grows by at
    // least one value each.
    let grown = wide - narrow;
    let per_value = u64::try_from(std::mem::size_of::<Value>()).expect("a size");
    assert!(
        grown >= 48 * per_value,
        "need grew by {grown} for 48 more operands"
    );
}

/// A balanced sum of `leaves` square roots of two: every root is inexact and
/// records a loss, while the frame's work and value stacks stay shallow.
fn lossy_tree(body: &mut term::Body, leaves: usize) -> filament_checked::node::NodeId {
    if leaves == 1 {
        let two = numeric::f64_literal(body, 2.0);
        return numeric::ieee_sqrt(body, RoundingMode::NearestEven, two);
    }
    let left = lossy_tree(body, leaves / 2);
    let right = lossy_tree(body, leaves / 2);
    numeric::ieee_op(
        body,
        ArithmeticOperator::Add,
        RoundingMode::NearestEven,
        left,
        right,
    )
}

/// `lossy() = sum of sqrt(2)`, and with `through_tail` `top() = lossy()`, the
/// tail call delivering the child's whole loss list to its caller.
fn lossy_package(leaves: usize, through_tail: bool) -> term::Package {
    let mut body = term::Body::new();
    lossy_tree(&mut body, leaves);
    let lossy = term::function(
        term::key(if through_tail { 2 } else { 1 }),
        "lossy",
        Vec::new(),
        numeric::f64_type(),
        body.finish(),
    );
    if !through_tail {
        return term::Package::new(vec![lossy]);
    }
    let mut top = term::Body::new();
    top.add(
        NodeKind::Call {
            function: 1,
            arguments: Vec::new(),
        },
        numeric::f64_type(),
    );
    let top = term::function(
        term::key(1),
        "top",
        Vec::new(),
        numeric::f64_type(),
        top.finish(),
    );
    term::Package::new(vec![top, lossy])
}

fn loss_need(leaves: usize, through_tail: bool) -> (u64, Evaluation) {
    measure_need(|bytes| run_package(&lossy_package(leaves, through_tail), bytes))
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn loss_lists_complete_at_the_need_and_stop_one_byte_below() {
    let (narrow, few) = loss_need(4, false);
    let (wide, many) = loss_need(64, false);
    assert!(few.losses.len() >= 4, "every root records its loss");
    assert!(many.losses.len() >= 64, "no loss is dropped at the need");
    // A balanced tree keeps the other stacks logarithmic, so the growth is the
    // loss list's.
    let per_loss = u64::try_from(std::mem::size_of::<LocatedLoss>()).expect("a size");
    let grown = wide - narrow;
    assert!(
        grown >= 60 * per_loss,
        "need grew by {grown} for 60 more losses"
    );
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_tail_call_delivers_its_child_losses_under_the_same_bound() {
    let (direct_need, direct) = loss_need(32, false);
    let (tail_need, delivered) = loss_need(32, true);
    assert_eq!(
        delivered.losses.len(),
        direct.losses.len(),
        "the tail call keeps the child's losses"
    );
    assert!(
        tail_need >= direct_need,
        "the caller's frame is held on top of the child's"
    );
}

/// A registered host body that records the pending bytes live while it runs,
/// then fails, or yields forever.
struct Observing {
    observed: Arc<AtomicU64>,
    fail: bool,
}

struct ObservingBody {
    observed: Arc<AtomicU64>,
    fail: bool,
}

impl BodyFactory for Observing {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(ObservingBody {
            observed: Arc::clone(&self.observed),
            fail: self.fail,
        })
    }
}

impl Body for ObservingBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        self.observed.store(exec.pending().live(), Ordering::SeqCst);
        if self.fail {
            Err(BodyFailure::Allocation { requested_bytes: 3 })
        } else {
            Ok(Transition::Continue)
        }
    }
}

/// `root() = 1 + callee(1)` where `callee` is a registered host body: the root
/// frame is suspended, holding pending storage, while the body runs.
fn host_call_package() -> term::Package {
    let callee = {
        let mut body = term::Body::new();
        body.local(0, ValueType::Integer);
        term::function(
            term::key(2),
            "callee",
            vec![ValueType::Integer],
            ValueType::Integer,
            body.finish(),
        )
    };
    let mut root = term::Body::new();
    let one = root.int(1);
    let argument = root.int(1);
    let called = root.call(1, vec![argument]);
    root.arithmetic(Arithmetic::Add, one, called);
    let root = term::function(
        term::key(1),
        "root",
        Vec::new(),
        ValueType::Integer,
        root.finish(),
    );
    term::Package::new(vec![root, callee])
}

fn host_registry(
    package: &term::Package,
    factory: Observing,
) -> Registry<
    filament_eval::interp::FunctionClosure<'_, filament_eval::interp::env::ClosureEnvironment>,
> {
    let mut registry = package.registry();
    let signature = Signature::new(vec![ValueType::Integer], ValueType::Integer);
    assert_eq!(
        registry.register(term::key(2), &signature, factory),
        Admission::Accepted
    );
    registry
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_body_failure_leaves_no_live_bytes() {
    let package = host_call_package();
    let observed = Arc::new(AtomicU64::new(0));
    let mut registry = host_registry(
        &package,
        Observing {
            observed: Arc::clone(&observed),
            fail: true,
        },
    );
    let b = term::bounds();
    let mut exec = term::exec(&b);
    let environment = term::environment();
    let result = registry
        .begin_call(
            term::key(1),
            Vec::new(),
            SessionLimits::default(),
            &environment,
            &mut exec,
        )
        .and_then(filament_eval::Session::run);
    assert!(matches!(
        result,
        Err(CallFailure::Body(failure)) if *failure == BodyFailure::Allocation { requested_bytes: 3 }
    ));
    assert!(
        observed.load(Ordering::SeqCst) > 0,
        "the suspended root frame held pending storage when the body failed"
    );
    assert_eq!(exec.pending().live(), 0, "no live bytes after the failure");
}

#[trace("TC-009", "FR-020-AC-4")]
#[test]
fn a_dropped_interpreted_session_leaves_no_live_bytes() {
    let package = host_call_package();
    let observed = Arc::new(AtomicU64::new(0));
    let mut registry = host_registry(
        &package,
        Observing {
            observed: Arc::clone(&observed),
            fail: false,
        },
    );
    let b = term::bounds();
    let mut exec = term::exec(&b);
    let environment = term::environment();
    {
        let mut session = registry
            .begin_call(
                term::key(1),
                Vec::new(),
                SessionLimits::default(),
                &environment,
                &mut exec,
            )
            .expect("admitted");
        while observed.load(Ordering::SeqCst) == 0 {
            match session.step() {
                Progress::Runnable(next) => session = next,
                Progress::Terminal(_) => panic!("the yielding body never ends"),
            }
        }
        drop(session);
    }
    assert_eq!(exec.pending().live(), 0, "no live bytes after the drop");
}
