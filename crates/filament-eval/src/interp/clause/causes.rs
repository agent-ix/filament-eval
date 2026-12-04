// SPDX-License-Identifier: AGPL-3.0-or-later
//! The four clause causes the node dispatch raises (FR-406 "Causes"), each
//! with one catalog code, field set and rendering.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};

use filament_semantic_value::call::WrongSnapshotCause;
use filament_semantic_value::catalog::{CatalogCode, CatalogCoded};

/// A read of a history field (FR-138) that holds no value at the instant the
/// read observes: the update of the step that reached the instant failed, so
/// the value is not known and a row must not read a stand-in.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct HistoryUnresolved {
    /// The history field's name.
    pub field: String,
}

impl CatalogCoded for HistoryUnresolved {
    /// `missing_declaration`/`missing-name`, naming the history field.
    fn catalog_code(&self) -> CatalogCode {
        CatalogCode::new("missing_declaration", "missing-name")
    }

    fn catalog_fields(&self) -> Option<BTreeMap<&'static str, String>> {
        Some(BTreeMap::from([("history", self.field.clone())]))
    }
}

/// FR-391 "Evaluation": a clause reads a population the observation does not
/// list `complete`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct NamedPopulationIncomplete {
    /// The population's declaration identity.
    pub population: String,
    /// Whether the observation lists a row for the population at all.
    pub listed: bool,
}

impl CatalogCoded for NamedPopulationIncomplete {
    /// `incomplete_population`, with cause `incomplete-scope` for a listed
    /// population that is not complete and `missing-required-artifact` for
    /// an unlisted one.
    fn catalog_code(&self) -> CatalogCode {
        let cause = if self.listed {
            "incomplete-scope"
        } else {
            "missing-required-artifact"
        };
        CatalogCode::new("incomplete_population", cause)
    }

    fn catalog_fields(&self) -> Option<BTreeMap<&'static str, String>> {
        Some(BTreeMap::from([("population", self.population.clone())]))
    }
}

/// `ProtocolClause`'s evaluation-time refusal cause over SV's
/// [`WrongSnapshotCause`]. The evaluator raises only `WrongAnchor`;
/// `ForbiddenPreRead` is a checking-time cause that the catalog code covers.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ProtocolClauseSnapshot {
    /// `wrong-anchor`: the required and the supplied anchor selection.
    WrongAnchor {
        /// The required anchor selection.
        required: &'static str,
        /// The supplied anchor selection.
        supplied: &'static str,
    },
    /// `forbidden-pre-read`: the exact prohibited read.
    ForbiddenPreRead {
        /// The prohibited read, rendered.
        read: String,
    },
}

impl ProtocolClauseSnapshot {
    /// The closed cause this payload belongs to.
    #[must_use]
    pub fn cause(&self) -> WrongSnapshotCause {
        match self {
            Self::WrongAnchor { .. } => WrongSnapshotCause::WrongAnchor,
            Self::ForbiddenPreRead { .. } => WrongSnapshotCause::ForbiddenPreRead,
        }
    }
}

impl CatalogCoded for ProtocolClauseSnapshot {
    fn catalog_code(&self) -> CatalogCode {
        match self {
            Self::WrongAnchor { .. } => CatalogCode::new("wrong_snapshot", "wrong-anchor"),
            Self::ForbiddenPreRead { .. } => {
                CatalogCode::new("wrong_snapshot", "forbidden-pre-read")
            }
        }
    }

    /// `wrong-anchor` has `required` and `supplied`; `forbidden-pre-read`
    /// has `read`.
    fn catalog_fields(&self) -> Option<BTreeMap<&'static str, String>> {
        Some(match self {
            Self::WrongAnchor { required, supplied } => BTreeMap::from([
                ("required", (*required).to_string()),
                ("supplied", (*supplied).to_string()),
            ]),
            Self::ForbiddenPreRead { read } => BTreeMap::from([("read", read.clone())]),
        })
    }
}

/// A population query reached a clause body with a population operand that
/// admission did not supply.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ProtocolClauseUnsupported {
    /// `allInstances<T>(p)`.
    AllInstances,
    /// `lookup<T>(p, r) absent m`.
    Lookup,
}

impl ProtocolClauseUnsupported {
    fn construct(self) -> &'static str {
        match self {
            Self::AllInstances => "allInstances",
            Self::Lookup => "lookup",
        }
    }
}

impl CatalogCoded for ProtocolClauseUnsupported {
    /// `unknown_required_feature`/`unsupported-feature`, naming the
    /// construct.
    fn catalog_code(&self) -> CatalogCode {
        CatalogCode::new("unknown_required_feature", "unsupported-feature")
    }

    fn catalog_fields(&self) -> Option<BTreeMap<&'static str, String>> {
        Some(BTreeMap::from([(
            "construct",
            self.construct().to_string(),
        )]))
    }
}
