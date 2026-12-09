// SPDX-License-Identifier: AGPL-3.0-or-later
//! The static loss of a collection kind conversion.

use filament_checked::node::{CollectionLoss, CollectionProperty};
use filament_exact::CollectionKind;
use filament_semantic_value::location::{ExpressionLocation, ExpressionOwner};
use ix_trace_rs::trace;

/// Each of the sixteen conversions discards what the source kind has and the
/// target kind lacks, in the order `order`, `uniqueness`, `multiplicity`.
#[trace("FSpec-TC-190", "FSpec-FR-145-AC-7")]
#[test]
fn a_conversion_discards_the_source_properties_its_target_lacks() {
    use CollectionKind::{Bag, OrderedSet, Sequence, Set};
    let expected: [(CollectionKind, [&[&str]; 4]); 4] = [
        (
            Sequence,
            [
                &[],
                &["order", "multiplicity"],
                &["order"],
                &["multiplicity"],
            ],
        ),
        (Set, [&["uniqueness"], &[], &["uniqueness"], &[]]),
        (Bag, [&[], &["multiplicity"], &[], &["multiplicity"]]),
        (
            OrderedSet,
            [&["uniqueness"], &["order"], &["order", "uniqueness"], &[]],
        ),
    ];
    for (source, row) in expected {
        for (target, discarded) in [Sequence, Set, Bag, OrderedSet].into_iter().zip(row) {
            let loss = CollectionLoss {
                location: ExpressionLocation::root(ExpressionOwner::Expression),
                discarded: CollectionProperty::discarded(source, target),
            };
            assert_eq!(
                loss.discarded
                    .iter()
                    .map(|property| property.as_str())
                    .collect::<Vec<_>>(),
                discarded,
                "{source:?} to {target:?}"
            );
        }
    }
}
