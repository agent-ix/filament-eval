// SPDX-License-Identifier: AGPL-3.0-or-later
//! Capability vocabulary values recorded on checked declarations (FR-400).

/// One of the closed FR-290 capability-kind labels.
///
/// This value records which claim a declaration requests. It does not grant
/// checking, proof, or execution authority. Wire conversion and applicability
/// policy remain with the FSL checker.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Capability {
    /// A value declaration or pure Boolean claim.
    ValueValidity,
    /// A state declaration or operation contract.
    OperationContract,
    /// A finite replay claim.
    FiniteReplay,
    /// A temporal trace claim.
    TemporalSatisfaction,
    /// Global protocol conformance.
    GlobalConformance,
    /// Protocol monitorability.
    Monitorability,
    /// Local protocol projection.
    LocalProjection,
    /// Protocol refinement.
    Refinement,
    /// Protocol realizability.
    Realizability,
    /// Protocol composition.
    Composition,
    /// Probabilistic satisfaction.
    ProbabilisticSatisfaction,
    /// Real-time schedulability.
    Schedulability,
    /// Probe-only variant that forces consumers to handle new kinds.
    #[cfg(seam_probe)]
    __SeamProbe,
}

/// The declaration family that owns a claim in the checked package.
///
/// This is the FR-290 declaration-family axis, distinct from the semantic
/// checking-family classification.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DeclarationFamily {
    /// A value declaration or pure Boolean claim.
    Value,
    /// A state declaration or operation contract.
    StateModel,
    /// A temporal-trace claim.
    TemporalTrace,
    /// A relation clause or model refinement claim.
    RelationClaim,
    /// A protocol declaration claim.
    Protocol,
    /// A probabilistic claim.
    Probabilistic,
    /// A real-time task-set claim.
    RealTime,
}
