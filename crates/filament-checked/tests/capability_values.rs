// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400-AC-5's checked capability value closure.

use std::collections::HashSet;

use filament_checked::model::capability::{Capability, DeclarationFamily};
use ix_trace_rs::trace;

#[trace("FR-400-AC-5")]
#[test]
fn capability_and_declaration_family_are_public_plain_values() {
    let capabilities = [
        Capability::ValueValidity,
        Capability::OperationContract,
        Capability::FiniteReplay,
        Capability::TemporalSatisfaction,
        Capability::GlobalConformance,
        Capability::Monitorability,
        Capability::LocalProjection,
        Capability::Refinement,
        Capability::Realizability,
        Capability::Composition,
        Capability::ProbabilisticSatisfaction,
        Capability::Schedulability,
    ];
    let capability = Capability::OperationContract;
    let same = capability;
    let family = DeclarationFamily::StateModel;

    assert_eq!(capabilities.len(), 12);
    assert_eq!(capability, same);
    assert_eq!(HashSet::from([capability, same]).len(), 1);
    assert_eq!(family, DeclarationFamily::StateModel);
}
