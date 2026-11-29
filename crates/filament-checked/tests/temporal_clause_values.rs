// SPDX-License-Identifier: AGPL-3.0-or-later
//! FR-400's span-free temporal clause values.
#![cfg(feature = "construct")]

use std::collections::{BTreeMap, BTreeSet};

use filament_checked::construct;
use filament_checked::model::temporal::{
    Activation, ModelTimeBinding, TemporalClaim, TemporalProfile, TimeSourceKind,
};
use filament_exact::{EffectiveId, Integer, OriginalDeclarationKey, Rational};
use filament_semantic_value::bound::DomainKind;
use filament_semantic_value::fairness::FairnessKind;
use ix_trace_rs::trace;

#[trace("FR-400-AC-8")]
#[test]
fn temporal_clause_values_preserve_profile_claim_and_clock_data() {
    let object = EffectiveId::new(None, OriginalDeclarationKey::new("fixture", "counter"));
    let population = construct::population_domain(object.clone(), 2, Some(7));
    let temporal_claim: TemporalClaim = construct::temporal_claim(
        BTreeMap::from([((0, vec![1, 3]), DomainKind::Integer)]),
        true,
        vec![population.clone()],
        BTreeSet::from([FairnessKind::Strong]),
        true,
    );
    let clock: ModelTimeBinding = construct::model_time_binding(
        "counter-model".to_owned(),
        TimeSourceKind::Tick {
            operation: "advance".to_owned(),
            period: Rational::from_integer(Integer::from(3_i64)),
        },
        "seconds".to_owned(),
    );

    let profile: TemporalProfile = TemporalProfile::Timed;
    assert_eq!(profile.identity(), "filament.temporal.timed/v1");
    assert!(!profile.is_bounded());
    let activation = Activation::Each { guarded: true };
    assert!(matches!(activation, Activation::Each { guarded: true }));
    assert_eq!(
        temporal_claim.kind(),
        filament_checked::model::capability::Capability::TemporalSatisfaction
    );
    assert_eq!(
        temporal_claim.parameter_domains(),
        &BTreeMap::from([((0, vec![1, 3]), DomainKind::Integer)])
    );
    assert!(temporal_claim.infinite_trace());
    assert_eq!(temporal_claim.populations(), &[population]);
    assert_eq!(
        temporal_claim.fairness(),
        &BTreeSet::from([FairnessKind::Strong])
    );
    assert!(temporal_claim.model_subject());
    assert_eq!(temporal_claim.populations()[0].object(), object);
    assert_eq!(temporal_claim.populations()[0].ordinal(), 2);
    assert_eq!(temporal_claim.populations()[0].maximum(), Some(7));
    assert_eq!(clock.model(), "counter-model");
    assert_eq!(clock.unit(), "seconds");
    assert_eq!(
        clock.source(),
        &TimeSourceKind::Tick {
            operation: "advance".to_owned(),
            period: Rational::from_integer(Integer::from(3_i64)),
        }
    );
}
