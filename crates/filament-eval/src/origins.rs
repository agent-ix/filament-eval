// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked occurrence provenance carried through an evaluation session.

use filament_checked::model::occurrence::OccurrenceMap;
use filament_exact::{Location, NodeKey, Origin};
use filament_semantic_value::location::ExpressionLocation;

/// The checked unit or standalone expression to which an expression path
/// belongs. Unit indices follow the closure's canonical unit order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginScope {
    /// A package in the closure, including its imported packages.
    Unit(usize),
    /// A standalone checked expression supplied for this entry.
    Expression,
}

/// One admitted body's checked origin and its occurrence-map scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedOrigin {
    /// The checked source occurrence of the body's root.
    pub root: Location,
    /// The occurrence-map scope of the body's expression paths.
    pub scope: OriginScope,
    /// The checked expression path of the root occurrence.
    pub root_path: ExpressionLocation,
}

impl CheckedOrigin {
    /// Construct the root context from an unambiguous checker-minted
    /// occurrence. If several records share the path, the plan owner must
    /// select its checked occurrence explicitly.
    #[must_use]
    pub fn from_path(
        scope: OriginScope,
        path: &ExpressionLocation,
        origins: &dyn CheckedOrigins,
    ) -> Option<Self> {
        let [(node, origin)] = origins.at(scope, path) else {
            return None;
        };
        Some(Self {
            root: Location::new(node.clone(), origin.clone()),
            scope,
            root_path: path.clone(),
        })
    }

    /// Confirm that the root is an actual occurrence in the supplied checked
    /// source, including when the root path contains several records.
    #[must_use]
    pub fn is_checked(&self, origins: &dyn CheckedOrigins) -> bool {
        origins
            .at(self.scope, &self.root_path)
            .iter()
            .any(|(node, origin)| node == self.root.node() && origin == self.root.occurrence())
    }

    /// Resolve a path with exactly one checked occurrence. If the path has
    /// several checked occurrences, inspect `origins.at` and choose the
    /// actual relevant occurrence; an arbitrary first row is not a location.
    #[must_use]
    pub fn location_at(
        &self,
        origins: &dyn CheckedOrigins,
        path: &ExpressionLocation,
    ) -> Option<Location> {
        let [(node, origin)] = origins.at(self.scope, path) else {
            return None;
        };
        Some(Location::new(node.clone(), origin.clone()))
    }
}

/// Read admitted occurrence records. The caller supplies the records
/// established by checking; evaluation neither generates nor renumbers them.
pub trait CheckedOrigins: Sync {
    /// All checked node and origin pairs at this expression path, in checked
    /// record order. An unknown scope or path returns an empty slice.
    fn at(&self, scope: OriginScope, path: &ExpressionLocation) -> &[(NodeKey, Origin)];
}

/// Borrow the actual checker-owned occurrence maps for a closure and, when
/// present, the separately checked standalone expression. No map is copied.
pub struct CheckedOriginMaps<'a> {
    /// One occurrence map per canonical closure unit.
    pub units: &'a [&'a OccurrenceMap<ExpressionLocation>],
    /// The standalone expression's occurrence records, if present.
    pub expression: Option<&'a OccurrenceMap<ExpressionLocation>>,
}

impl CheckedOrigins for CheckedOriginMaps<'_> {
    fn at(&self, scope: OriginScope, path: &ExpressionLocation) -> &[(NodeKey, Origin)] {
        let map = match scope {
            OriginScope::Unit(unit) => self.units.get(unit).copied(),
            OriginScope::Expression => self.expression,
        };
        map.map_or(&[], |map| map.at(path))
    }
}
