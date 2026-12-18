// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checked occurrence provenance carried through an evaluation session.

use filament_checked::model::node_keys::NodeKeyTable;
use filament_checked::model::occurrence::OccurrenceMap;
use filament_checked::node::CheckedNode;
use filament_checked::CheckedGraph;
use filament_exact::{Location, NodeKey, Origin};
use filament_semantic_value::location::ExpressionLocation;

const EXPRESSION_ROLE: &str = "expression";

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
    /// Construct the root context from the actual checked arena node.
    /// Occurrences of other nodes and roles at the same expression path
    /// do not participate in this selection.
    #[must_use]
    pub fn from_node(
        scope: OriginScope,
        node: CheckedNode<'_>,
        origins: &dyn CheckedOrigins,
    ) -> Option<Self> {
        Some(Self {
            root: checked_location(origins, scope, node)?,
            scope,
            root_path: node.location().clone(),
        })
    }

    /// Confirm that the root is an actual expression occurrence in the
    /// supplied checked source, even when the path contains other records.
    #[must_use]
    pub fn is_checked(&self, origins: &dyn CheckedOrigins) -> bool {
        self.root.occurrence().role().as_str() == EXPRESSION_ROLE
            && origins
                .at(self.scope, &self.root_path)
                .iter()
                .any(|(node, origin)| node == self.root.node() && origin == self.root.occurrence())
    }

    /// Resolve an actual checked node in this body's occurrence-map scope.
    #[must_use]
    pub fn location_of(
        &self,
        origins: &dyn CheckedOrigins,
        node: CheckedNode<'_>,
    ) -> Option<Location> {
        checked_location(origins, self.scope, node)
    }

    /// Resolve an expression path to its unique checker-minted expression
    /// occurrence in this origin's scope. Ambiguous paths are refused; a body
    /// never constructs or guesses an Exact `Origin`.
    #[must_use]
    pub fn location_at(
        &self,
        origins: &dyn CheckedOrigins,
        path: &ExpressionLocation,
    ) -> Option<Location> {
        if path.origin != self.root_path.origin {
            return None;
        }
        let mut matching = origins
            .at(self.scope, path)
            .iter()
            .filter(|(_, origin)| origin.role().as_str() == EXPRESSION_ROLE);
        let (node, occurrence) = matching.next()?;
        matching
            .next()
            .is_none()
            .then(|| Location::new(node.clone(), occurrence.clone()))
    }
}

/// Read admitted occurrence records. The caller supplies the records
/// established by checking; evaluation neither generates nor renumbers them.
pub trait CheckedOrigins: Sync {
    /// All checked node and origin pairs at this expression path, in checked
    /// record order. An unknown scope or path returns an empty slice.
    fn at(&self, scope: OriginScope, path: &ExpressionLocation) -> &[(NodeKey, Origin)];

    /// The checker-retained semantic key of the actual arena node. The
    /// checked body identity and node index distinguish nodes even where
    /// several lowered occurrences share one expression path.
    fn node_key(&self, scope: OriginScope, node: CheckedNode<'_>) -> Option<&NodeKey>;

    /// The checked expression occurrence of this actual node. By default
    /// resolve the matching key and the checker's `expression` role; other
    /// node or role records are irrelevant. If that pair has more than one
    /// occurrence at the path, an origin source with the checker's exact
    /// selection can override this method. It must return the actual
    /// checker-minted expression origin; the final resolver checks its role
    /// and membership independently of the override.
    fn selected_origin(&self, scope: OriginScope, node: CheckedNode<'_>) -> Option<&Origin> {
        let key = self.node_key(scope, node)?;
        let mut matching =
            self.at(scope, node.location())
                .iter()
                .filter_map(|(candidate, origin)| {
                    (candidate == key && origin.role().as_str() == EXPRESSION_ROLE)
                        .then_some(origin)
                });
        let selected = matching.next()?;
        matching.next().is_none().then_some(selected)
    }
}

/// Resolve the selected occurrence, confirming both the actual checked node
/// identity and that the supplied expression-role origin belongs to that
/// node at this path, including for an explicit selection override.
pub(crate) fn checked_location(
    origins: &dyn CheckedOrigins,
    scope: OriginScope,
    node: CheckedNode<'_>,
) -> Option<Location> {
    let key = origins.node_key(scope, node)?;
    let selected = origins.selected_origin(scope, node)?;
    if selected.role().as_str() != EXPRESSION_ROLE {
        return None;
    }
    origins
        .at(scope, node.location())
        .iter()
        .any(|(candidate, origin)| candidate == key && origin == selected)
        .then(|| Location::new(key.clone(), selected.clone()))
}

/// The checker-owned tables for a separately checked standalone expression.
/// Both tables must be from the check that produced its actual body.
#[derive(Clone, Copy)]
pub struct CheckedExpressionOrigins<'a> {
    /// The retained checked node keys, authenticated by body identity.
    pub node_keys: &'a NodeKeyTable,
    /// The occurrences recorded by that check.
    pub occurrences: &'a OccurrenceMap<ExpressionLocation>,
}

/// Borrow the actual checker-owned occurrence maps for a closure and, when
/// present, the separately checked standalone expression. No map is copied.
pub struct CheckedOriginMaps<'a> {
    /// One actual checked graph per canonical closure unit. The graph owns
    /// both the authenticated node keys and its checked occurrence map.
    pub units: &'a [&'a CheckedGraph],
    /// The standalone expression's occurrence records, if present.
    pub expression: Option<CheckedExpressionOrigins<'a>>,
}

impl CheckedOrigins for CheckedOriginMaps<'_> {
    fn at(&self, scope: OriginScope, path: &ExpressionLocation) -> &[(NodeKey, Origin)] {
        let map = match scope {
            OriginScope::Unit(unit) => self.units.get(unit).map(|graph| graph.occurrences()),
            OriginScope::Expression => self.expression.map(|source| source.occurrences),
        };
        map.map_or(&[], |map| map.at(path))
    }

    fn node_key(&self, scope: OriginScope, node: CheckedNode<'_>) -> Option<&NodeKey> {
        match scope {
            OriginScope::Unit(unit) => self.units.get(unit)?.node_key(node),
            OriginScope::Expression => self.expression?.node_keys.node_key(node),
        }
    }
}
