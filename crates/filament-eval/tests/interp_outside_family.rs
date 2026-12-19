// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test case TC-006 (trace: TC-006).
//!
//! A `Value`-family `Begin` over a node only the clause entry evaluates
//! faults before any charge.

#[path = "support/term.rs"]
mod term;

use filament_checked::NodeKind;
use filament_exact::{LimitKind, ValueType};
use filament_semantic_value::catalog::InternalFault;
use ix_trace_rs::trace;
use term::{evaluate, expression, Body, Package};

use filament_eval::CallFailure;

fn body_with(kind: impl FnOnce(&mut Body) -> NodeKind) -> filament_checked::CheckedBody {
    let mut body = Body::new();
    let kind = kind(&mut body);
    body.add(kind, ValueType::Integer);
    body.finish()
}

#[test]
#[trace("FR-015-AC-6")]
fn pre_history_population_kinds_fault_with_no_charge() {
    type KindBuilder = Box<dyn FnOnce(&mut Body) -> NodeKind>;

    let population = filament_checked::key::DeclarationKey {
        package: "p".into(),
        node: "n".into(),
    };
    let kinds: [(&str, KindBuilder); 4] = [
        ("pre", Box::new(|body| NodeKind::Pre(body.int(1)))),
        (
            "named population",
            Box::new({
                let population = population.clone();
                move |_| NodeKind::NamedPopulation {
                    population,
                    members: Vec::new(),
                }
            }),
        ),
        (
            "population objects",
            Box::new({
                let population = population.clone();
                move |_| NodeKind::PopulationObjects { population }
            }),
        ),
        (
            "history",
            Box::new(|body| NodeKind::History {
                reference: body.int(1),
                object_type: filament_exact::EffectiveId::new(
                    None,
                    filament_exact::OriginalDeclarationKey::new("p", "t"),
                ),
                field: "f".into(),
            }),
        ),
    ];
    for (name, kind) in kinds {
        let package = Package::new(Vec::new());
        let (result, meter) = evaluate(
            &package,
            expression(Vec::new(), body_with(kind)),
            Vec::new(),
            10_000,
        );
        let CallFailure::Fault(fault) = result.map(|_| ()).unwrap_err() else {
            panic!("{name}: expected a fault");
        };
        assert_eq!(
            fault,
            InternalFault::new("filament-eval", "outside-value-family"),
            "{name}"
        );
        assert_eq!(meter.consumed(LimitKind::WorkUnits), 0, "{name}");
        assert_eq!(meter.pending.stream_ordinal, 0, "{name}");
    }
}
