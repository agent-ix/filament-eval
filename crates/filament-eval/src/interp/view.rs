// SPDX-License-Identifier: AGPL-3.0-or-later
//! The in-process handoff (FR-403, "The checked closure and checked input it
//! reads"): the checked views of one package, borrowed from the consumer.

use filament_checked::model::dispatch::DispatchTable;
use filament_checked::model::function::CheckedFunctions;
use filament_checked::model::scope::CheckedScopeView;

/// The checked views of one package of a closure: its functions, its scope
/// view and its dispatch tables.
///
/// The consumer builds one view per package from its one admitted checked
/// package: `units[0]` of a closure is the root package and the rest are its
/// dependency closure. The evaluator reads each view only through
/// `filament-checked`'s public read accessors and resolves no name.
#[derive(Clone, Copy, Debug)]
pub struct UnitView<'g> {
    /// The package's checked functions, in the index order its call nodes use.
    pub functions: &'g CheckedFunctions,
    /// The package's evaluator-facing scope view.
    pub scope: &'g CheckedScopeView,
    /// The package's dispatch tables, in the index its dispatch nodes use.
    pub dispatch: &'g [DispatchTable],
}
