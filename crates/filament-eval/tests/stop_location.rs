// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-020 (TC-009): the checked location of a stop through real origin
//! tables, and the storage denial of a delivered child.

#[path = "support/term.rs"]
mod term;

use std::num::NonZeroU64;

use filament_checked::node::{CheckedNode, NodeId};
use filament_eval::origins::{CheckedOrigins, OriginScope};
use filament_eval::{
    Body, BodyFactory, BodyFailure, CallFailure, Evaluation, Exec, FamilyOutcome, LiveContext,
    Resume, SessionLimits, Signature, StopAtStep, StorageLimits, Transition,
};
use filament_exact::{
    Cancel, CancelCause, IeeeFlag, NodeKey, Origin, Outcome, PhysicalStop, Role, Stop, StopRecord,
    ValueType,
};
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use filament_semantic_value::loss::{LocatedLoss, ValueLoss};
use ix_trace_rs::trace;
use term::{Body as BodyBuilder, Package, bounds, bounds_with, count_function, function, int, key};

/// Origin tables that name every node of a body: node `i` has the key
/// `key(1000 + i)` and one expression occurrence.
struct EveryNode {
    keys: Vec<NodeKey>,
    pairs: Vec<(NodeKey, Origin)>,
}

impl EveryNode {
    fn new() -> Self {
        let bounds = bounds();
        let storage = term::storage();
        let keys: Vec<NodeKey> = (0..64).map(|index| key(1000 + index)).collect();
        let origin = Role::construct("expression".into(), &bounds, &storage)
            .and_then(|role| Origin::construct(role, 0, &bounds, &storage))
            .expect("an origin builds");
        let pairs = keys
            .iter()
            .map(|node| (node.clone(), origin.clone()))
            .collect();
        Self { keys, pairs }
    }
}

impl CheckedOrigins for EveryNode {
    fn at(&self, _scope: OriginScope, _path: &ExpressionLocation) -> &[(NodeKey, Origin)] {
        &self.pairs
    }

    fn node_key(&self, _scope: OriginScope, node: CheckedNode<'_>) -> Option<&NodeKey> {
        self.keys.get(NodeId::index(node.id()))
    }
}

fn record_of(evaluation: &Evaluation) -> &StopRecord {
    evaluation.stop.as_deref().expect("a stop carries a record")
}

fn run_count(
    origins: &EveryNode,
    bounds: &filament_exact::Bounds,
    stop_at: Option<StopAtStep>,
    depth: i64,
    limits: SessionLimits,
    after_begin: impl FnOnce(),
) -> Evaluation {
    let package = Package::new(vec![count_function(key(1), 100)]);
    let mut exec = Exec::new(bounds, origins, StorageLimits::default());
    if let Some(stop_at) = stop_at {
        exec = exec.stopping_at(stop_at);
    }
    let mut registry = package.registry();
    let environment = term::environment();
    let session = registry
        .begin_call(key(1), vec![int(depth)], limits, &environment, &mut exec)
        .expect("admitted");
    after_begin();
    session.run().expect("a stop is an evaluation")
}

/// A cancel observed at an interpreted node keeps the node's checked
/// location, and the stop-at-step replay of it reports the same one.
#[test]
#[trace("TC-009", "FR-020-AC-5")]
fn a_cancel_stop_and_its_replay_have_the_same_checked_location() {
    let origins = EveryNode::new();
    let cancel = Cancel::new();
    let observing = bounds_with(cancel.clone());
    let recorded = run_count(
        &origins,
        &observing,
        None,
        3,
        SessionLimits::default(),
        || {
            cancel.cancel(CancelCause::Requested);
        },
    );
    let location = record_of(&recorded).location.clone();
    assert!(location.is_some(), "the cancelled node has a location");

    let quiet = bounds();
    let step = NonZeroU64::new(
        record_of(&recorded)
            .steps
            .expect("a recorded stop has a dispatch number"),
    )
    .expect("a dispatch number");
    let replayed = run_count(
        &origins,
        &quiet,
        Some(StopAtStep {
            step,
            cause: CancelCause::Requested,
        }),
        3,
        SessionLimits::default(),
        || {},
    );
    assert_eq!(record_of(&replayed), record_of(&recorded));
}

/// A stop deep in a recursion lists its callee frames with their resolved
/// call sites and resolves the location of the stopped node.
#[test]
#[trace("TC-009", "FR-020-AC-5")]
fn a_nested_stop_resolves_its_location_and_call_sites() {
    let origins = EveryNode::new();
    let quiet = bounds();
    let evaluation = run_count(
        &origins,
        &quiet,
        None,
        5,
        SessionLimits {
            live_occurrences: 4,
            ..SessionLimits::default()
        },
        || {},
    );
    let record = record_of(&evaluation);
    assert!(record.location.is_some());
    assert!(
        record.call_stack.len() > 1,
        "the recursion left frames open"
    );
    let callee_frames = &record.call_stack[..record.call_stack.len() - 1];
    assert!(callee_frames.iter().all(|frame| frame.location.is_some()));
}

/// `tail() = constant()`: the call has no operands and is the last work of the
/// frame, so its result is delivered to a frame with nothing left to run and an
/// empty value stack that the delivery must grow.
fn tail_call_package() -> Package {
    let mut body = BodyBuilder::new();
    body.call(1, Vec::new());
    let tail = function(
        key(2),
        "tail",
        Vec::new(),
        ValueType::Integer,
        body.finish(),
    );
    let mut body = BodyBuilder::new();
    body.int(7);
    let constant = function(
        key(1),
        "constant",
        Vec::new(),
        ValueType::Integer,
        body.finish(),
    );
    Package::new(vec![tail, constant])
}

/// A host body whose one result carries many losses.
struct ManyLosses;

impl BodyFactory for ManyLosses {
    fn begin(&self) -> Box<dyn Body> {
        Box::new(ManyLossesBody)
    }
}

struct ManyLossesBody;

const LOSSES: usize = 64;

impl Body for ManyLossesBody {
    fn resume(
        &mut self,
        _input: Resume,
        _context: &mut LiveContext,
        _exec: &mut Exec<'_>,
    ) -> Result<Transition, BodyFailure> {
        let losses = (0..LOSSES)
            .map(|_| LocatedLoss {
                location: ExpressionLocation::root(ExpressionOwner::Expression),
                loss: ValueLoss::IeeeFlags([IeeeFlag::Inexact].into_iter().collect()),
            })
            .collect();
        Ok(Transition::Done(Evaluation {
            outcome: FamilyOutcome::Evaluated(Outcome::Completed(int(7))),
            location: None,
            losses,
            stop: None,
            peak_live_occurrences: 0,
        }))
    }
}

/// Every pending-storage bound either completes the tail call with all of its
/// child's losses, or stops with a located pending-storage denial. A denial
/// while the child's result is delivered to a frame with no work left is
/// neither a lost loss nor a fault.
#[test]
#[trace("TC-009", "FR-020-AC-4")]
fn a_storage_denial_delivering_a_tail_calls_losses_is_a_located_stop() {
    let package = tail_call_package();
    let environment = term::environment();
    let signature = Signature::new(Vec::<ValueType>::new(), ValueType::Integer);
    let mut denied_at_delivery = 0;
    let mut completed = false;
    for pending_bytes in 0..65_536_u64 {
        let b = bounds();
        let mut exec = Exec::new(
            &b,
            &term::NO_ORIGINS,
            StorageLimits {
                pending_bytes,
                ..StorageLimits::default()
            },
        );
        let mut registry = package.registry();
        assert_eq!(
            registry.register(key(1), &signature, ManyLosses),
            filament_eval::Admission::Accepted
        );
        let result = registry
            .begin_call(
                key(2),
                Vec::new(),
                SessionLimits::default(),
                &environment,
                &mut exec,
            )
            .and_then(filament_eval::Session::run);
        let evaluation = match result {
            Ok(evaluation) => evaluation,
            Err(CallFailure::Storage { .. }) => continue,
            Err(failure) => panic!("bound {pending_bytes}: a denial became {failure:?}"),
        };
        match &evaluation.outcome {
            FamilyOutcome::Evaluated(Outcome::Completed(_)) => {
                assert_eq!(evaluation.losses.len(), LOSSES, "no loss is dropped");
                completed = true;
                break;
            }
            FamilyOutcome::Evaluated(Outcome::Stopped(Stop::Physical(
                PhysicalStop::WorkspaceLimit { .. },
            ))) => {
                assert!(evaluation.stop.is_some(), "a stop carries a record");
                assert!(evaluation.location.is_some(), "the stop is located");
                if record_of(&evaluation).call_stack.len() == 1 {
                    denied_at_delivery += 1;
                }
            }
            other => panic!("bound {pending_bytes}: unexpected outcome {other:?}"),
        }
    }
    assert!(completed, "the tail call completes within 64 KiB");
    assert!(
        denied_at_delivery > 0,
        "some bound admits the frames but not the delivered losses"
    );
}
