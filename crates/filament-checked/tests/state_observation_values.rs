// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's state observation and population-bound read values.
#![cfg(feature = "construct")]

use filament_checked::construct;
use filament_checked::model::observation::{Observation as ReadObservation, Observations};
use filament_checked::model::population::CheckedPopulationBound;
use filament_exact::Identifier;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

#[trace("FR-400-AC-8")]
#[test]
fn state_observation_values_preserve_locations_order_and_bound_identity() {
    let owner = ExpressionOwner::StateClause {
        clause: "bounded_count".to_owned(),
        index: 0,
    };
    let root = ExpressionLocation::root(owner);
    let child = root.child(2);
    let observations: Observations = construct::observations(vec![
        (child.clone(), ReadObservation::Post),
        (root.clone(), ReadObservation::Pre),
    ]);

    assert_eq!(observations.of_read(&root), Some(ReadObservation::Pre));
    assert_eq!(observations.of_read(&child), Some(ReadObservation::Post));
    let ordered = observations.iter().collect::<Vec<_>>();
    assert_eq!(ordered.len(), 2);
    assert_eq!(ordered[0], (&root, ReadObservation::Pre));
    assert_eq!(ordered[1], (&child, ReadObservation::Post));

    let bound: CheckedPopulationBound = construct::checked_population_bound(
        "small_counter".to_owned(),
        "counter-model".to_owned(),
        Identifier::new("SmallCounter").expect("fixture population identifier"),
        12,
    );
    assert_eq!(bound.label(), "small_counter");
    assert_eq!(bound.model(), "counter-model");
    assert_eq!(bound.population().as_str(), "SmallCounter");
    assert_eq!(bound.maximum(), 12);
}
