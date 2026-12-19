// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bounded copies of checked temporal clauses (FR-020-AC-11).
//!
//! The containers, names, formula arena and claim maps are reserved on one
//! lease before they are made. Bodies are copied under that same lease. Exact
//! numbers and type descriptors are copied by the kernel, which keeps their
//! bytes in the copies' own leases for as long as the copy lives. Shared
//! handles (node keys, effective identities, origins) are retained, not
//! duplicated.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::mem::size_of;

use filament_exact::{Bounds, Needed, PhysicalStop, Rational, Stop, StorageBudget, ValueType};
use filament_semantic_value::bound::{DomainKind, TimedInterval};
use filament_semantic_value::fairness::{FairnessConstraint, FairnessKind, FairnessOperation};
use ix_trace_rs::implements;

use super::{
    AggregateKind, AggregateWindow, CheckedAggregate, CheckedAggregateConditions, CheckedFormula,
    CheckedInterval, CheckedTemporalClause, CheckedTemporalClauseNode, DurationWindow, FormulaNode,
    TemporalClaim, TimedPropertyForm,
};
use crate::held::Held;
use crate::node::CheckedBody;

impl CheckedTemporalClause {
    /// Copy this clause, its names, formula, claim and aggregate terms, under
    /// the caller's bounds and storage budget. The containers and strings are
    /// held under one lease reserved before they grow; each exact number and
    /// type keeps its own lease for as long as the copy lives. Cancellation is
    /// polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-11")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        self.copy_in(&mut Held::new(bounds, storage)?)
    }

    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        let mut captures = held.vector(self.captures.len())?;
        for capture in &self.captures {
            let capture = named_type(held, capture)?;
            captures.push(capture);
        }
        let mut fairness = held.vector(self.fairness.len())?;
        for constraint in &self.fairness {
            let name = held.text(constraint.operation().name())?;
            fairness.push(FairnessConstraint::new(
                constraint.kind(),
                FairnessOperation::new(constraint.operation().declaring_type(), name),
                constraint.granularity(),
            ));
        }
        let mut protocol_fairness = held.vector(self.protocol_fairness.len())?;
        for obligation in &self.protocol_fairness {
            let obligation = obligation.copy_in(held)?;
            protocol_fairness.push(obligation);
        }
        held.map_nodes::<usize, CheckedAggregate>(self.aggregates.len())?;
        let mut aggregates = held.vector(self.aggregates.len())?;
        for (index, aggregate) in &self.aggregates {
            aggregates.push((*index, aggregate.copy_in(held)?));
        }
        Ok(Self {
            name: held.text(&self.name)?,
            profile: self.profile,
            over: named_type(held, &self.over)?,
            clock: held.text(&self.clock)?,
            clock_binding: self.clock_binding.clone(),
            horizon: self.horizon,
            formula: self.formula.copy_in(held)?,
            activation: self.activation,
            trigger: self
                .trigger
                .as_ref()
                .map(|trigger| named_type(held, trigger))
                .transpose()?,
            captures,
            fairness,
            protocol_fairness,
            claim: self.claim.copy_in(held)?,
            capture_site: self.capture_site,
            aggregates: aggregates.into_iter().collect(),
            property_form: self.property_form,
            timed_form: self
                .timed_form
                .as_ref()
                .map(|form| form.copy_in(held))
                .transpose()?,
        })
    }
}

impl CheckedAggregateConditions {
    /// Copy these aggregate expressions under the caller's bounds and storage
    /// budget. Every body and its names are held under one lease reserved
    /// before they grow; each nested type keeps its own lease for as long as
    /// the copy lives. Cancellation is polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-11")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        self.copy_in(&mut Held::new(bounds, storage)?)
    }

    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        Ok(Self {
            value: optional_slotted(held, &self.value)?,
            filter: optional_slotted(held, &self.filter)?,
            predicate: optional_slotted(held, &self.predicate)?,
            threshold: slotted(held, &self.threshold)?,
        })
    }
}

impl CheckedTemporalClauseNode {
    /// Copy this clause node, its clause, identities and every condition body,
    /// under the caller's bounds and storage budget. The containers, names and
    /// bodies are held under one lease reserved before they grow; each nested
    /// type keeps its own lease for as long as the copy lives. Cancellation is
    /// polled before each growth.
    ///
    /// # Errors
    ///
    /// The kernel stop of the caller's bounds or storage budget; no copied byte
    /// stays reserved.
    #[implements("FR-020-AC-11")]
    pub fn checked_copy(&self, bounds: &Bounds, storage: &StorageBudget) -> Result<Self, Stop> {
        let mut held = Held::new(bounds, storage)?;
        let held = &mut held;
        let mut formula_nodes = held.vector(self.formula_nodes.len())?;
        formula_nodes.extend(self.formula_nodes.iter().cloned());
        let mut captures = held.vector(self.captures.len())?;
        for capture in &self.captures {
            let capture = slotted(held, capture)?;
            captures.push(capture);
        }
        held.map_nodes::<usize, (CheckedBody, usize)>(self.conditions.len())?;
        let mut conditions = held.vector(self.conditions.len())?;
        for (index, condition) in &self.conditions {
            conditions.push((*index, slotted(held, condition)?));
        }
        held.map_nodes::<usize, CheckedAggregateConditions>(self.aggregates.len())?;
        let mut aggregates = held.vector(self.aggregates.len())?;
        for (index, aggregate) in &self.aggregates {
            aggregates.push((*index, aggregate.copy_in(held)?));
        }
        Ok(Self {
            clause: self.clause.copy_in(held)?,
            identity: self.identity.clone(),
            claim: self.claim.clone(),
            over: self.over.clone(),
            formula_nodes,
            conditions: conditions.into_iter().collect(),
            aggregates: aggregates.into_iter().collect(),
            guard: optional_slotted(held, &self.guard)?,
            captures,
        })
    }
}

fn named_type(
    held: &mut Held<'_>,
    (name, ty): &(alloc::string::String, ValueType),
) -> Result<(alloc::string::String, ValueType), Stop> {
    Ok((held.text(name)?, held.value_type(ty)?))
}

fn slotted(
    held: &mut Held<'_>,
    (body, slots): &(CheckedBody, usize),
) -> Result<(CheckedBody, usize), Stop> {
    Ok((body.copy_in(held)?, *slots))
}

fn optional_slotted(
    held: &mut Held<'_>,
    pair: &Option<(CheckedBody, usize)>,
) -> Result<Option<(CheckedBody, usize)>, Stop> {
    pair.as_ref().map(|pair| slotted(held, pair)).transpose()
}

fn rational(held: &Held<'_>, value: &Rational) -> Result<Rational, Stop> {
    value.checked_copy(held.bounds(), held.storage())
}

impl CheckedFormula {
    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        let mut nodes = held.vector::<FormulaNode>(self.nodes.len())?;
        for node in &self.nodes {
            held.poll()?;
            let node = match node {
                FormulaNode::Constant(value) => FormulaNode::Constant(*value),
                FormulaNode::Holds => FormulaNode::Holds,
                FormulaNode::Aggregate => FormulaNode::Aggregate,
                FormulaNode::Not(operand) => FormulaNode::Not(*operand),
                FormulaNode::And(left, right) => FormulaNode::And(*left, *right),
                FormulaNode::Or(left, right) => FormulaNode::Or(*left, *right),
                FormulaNode::Implies(left, right) => FormulaNode::Implies(*left, *right),
                FormulaNode::Unary {
                    operator,
                    interval,
                    operand,
                } => FormulaNode::Unary {
                    operator: *operator,
                    interval: copy_interval(held, interval.as_ref())?,
                    operand: *operand,
                },
                FormulaNode::Binary {
                    operator,
                    interval,
                    left,
                    right,
                } => FormulaNode::Binary {
                    operator: *operator,
                    interval: copy_interval(held, interval.as_ref())?,
                    left: *left,
                    right: *right,
                },
            };
            nodes.push(node);
        }
        Ok(Self {
            nodes,
            root: self.root,
        })
    }
}

fn copy_interval(
    held: &Held<'_>,
    interval: Option<&CheckedInterval>,
) -> Result<Option<CheckedInterval>, Stop> {
    Ok(match interval {
        None => None,
        Some(CheckedInterval::Steps(steps)) => Some(CheckedInterval::Steps(*steps)),
        Some(CheckedInterval::Timed(timed)) => {
            Some(CheckedInterval::Timed(copy_timed(held, timed)?))
        }
    })
}

/// A timed interval of copied endpoints. The endpoints keep their own leases;
/// the kernel checks the interval again on the copies.
fn copy_timed(held: &Held<'_>, interval: &TimedInterval) -> Result<TimedInterval, Stop> {
    let lower = rational(held, interval.lower())?;
    let made = match interval.upper() {
        Some(upper) => TimedInterval::new(
            lower,
            interval.lower_closed(),
            rational(held, upper)?,
            interval.upper_closed(),
            held.bounds(),
            held.storage(),
        ),
        None => TimedInterval::unbounded(lower, interval.lower_closed(), held.bounds()),
    };
    made.map_err(|error| match error {
        filament_semantic_value::bound::TimedIntervalError::Stopped(stop) => stop,
        // The source interval was admitted and its endpoints are equal, so
        // the copy is admitted too.
        // Unreachable: see above; a stop of the caller's storage is the
        // closest honest refusal.
        filament_semantic_value::bound::TimedIntervalError::Invalid(_) => {
            Stop::Physical(PhysicalStop::Capacity {
                requested: Needed::Unrepresentable,
            })
        }
    })
}

impl TimedPropertyForm {
    fn copy_in(&self, held: &Held<'_>) -> Result<Self, Stop> {
        Ok(match self {
            Self::TimedInvariant => Self::TimedInvariant,
            Self::BoundedWindow { horizon } => Self::BoundedWindow {
                horizon: rational(held, horizon)?,
            },
            Self::TimedSafety => Self::TimedSafety,
            Self::TimedLiveness => Self::TimedLiveness,
        })
    }
}

impl CheckedAggregate {
    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        let kind = match &self.kind {
            AggregateKind::Count => AggregateKind::Count,
            AggregateKind::Sum => AggregateKind::Sum,
            AggregateKind::Min => AggregateKind::Min,
            AggregateKind::Max => AggregateKind::Max,
            AggregateKind::Fraction => AggregateKind::Fraction,
            AggregateKind::Quantile(level) => AggregateKind::Quantile(rational(held, level)?),
        };
        let window = match &self.window {
            AggregateWindow::Positions { lower, upper } => AggregateWindow::Positions {
                lower: *lower,
                upper: *upper,
            },
            AggregateWindow::Duration(window) => {
                held.grow(size_of::<DurationWindow>())?;
                AggregateWindow::Duration(Box::new(DurationWindow {
                    lower: rational(held, &window.lower)?,
                    upper: rational(held, &window.upper)?,
                    unit: window.unit.clone(),
                }))
            }
        };
        Ok(Self {
            kind,
            window,
            min_count: self.min_count,
            comparison: self.comparison,
        })
    }
}

impl TemporalClaim {
    fn copy_in(&self, held: &mut Held<'_>) -> Result<Self, Stop> {
        held.map_nodes::<(usize, Vec<u32>), DomainKind>(self.parameter_domains.len())?;
        let mut domains = held.vector(self.parameter_domains.len())?;
        for ((index, path), kind) in &self.parameter_domains {
            domains.push(((*index, held.slice(path)?), *kind));
        }
        let mut populations = held.vector(self.populations.len())?;
        populations.extend(self.populations.iter().cloned());
        held.map_nodes::<FairnessKind, ()>(self.fairness.len())?;
        Ok(Self {
            kind: self.kind,
            parameter_domains: domains.into_iter().collect::<BTreeMap<_, _>>(),
            infinite_trace: self.infinite_trace,
            populations,
            fairness: self.fairness.iter().copied().collect::<BTreeSet<_>>(),
            model_subject: self.model_subject,
        })
    }
}
