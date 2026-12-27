// SPDX-License-Identifier: AGPL-3.0-or-later
//! The evaluation-result member of the PL-3 canonical JSON response.
//!
//! The caller owns framing, correlation, canonical JSON admission and the
//! lease for retained result metadata. This module writes into the existing
//! canonical writer and reads one admitted node using exact array arities.
//! Decoding yields the same execution-seam types that local bodies return.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::alloc::Layout;

use filament_canonical::{Error, Items, Node, NodeRef, Sink, Writer};
use filament_exact::{
    Bounds, CheckedInvariantCause, Location, Needed, NodeKey, PhysicalStop, Stop, StorageLease,
    Value,
};
use filament_semantic_value::{
    call::InputRefusal,
    declaration::EnvironmentFailure,
    location::ExpressionLocation,
    loss::ValueLoss,
    supplied_stop::{SuppliedStop, UnsupportedHelperStop},
};
use ix_trace_rs::implements;

use crate::{CallAdmissionFailure, CallFailure, Evaluation, FamilyResult, UnsupportedEntry};

mod evaluation;
mod failure;
#[cfg(test)]
mod tests;

const VERSION: &str = "filament.evaluation-result/v1";

/// A refusal of the result wire, separate from a decoded call failure.
#[derive(Debug, thiserror::Error)]
pub enum ResultWireError {
    /// A malformed or incompatible result member.
    #[error("invalid evaluation result wire")]
    Invalid,
    /// The checked owner has no reversible adapter for this payload.
    #[error("evaluation result payload has no admitted wire owner")]
    UnsupportedOwner,
    /// The wire operation reached a caller limit or cancellation.
    #[error("evaluation result wire stopped: {0:?}")]
    Stopped(Stop),
    /// The enclosing canonical writer refused an event.
    #[error(transparent)]
    Canonical(#[from] Error),
}

impl From<Stop> for ResultWireError {
    fn from(stop: Stop) -> Self {
        Self::Stopped(stop)
    }
}

type WireResult<T> = Result<T, ResultWireError>;

/// A checked owner of one typed leaf in a result document.
///
/// A value adapter writes the FR-181 semantic value directly as a JSON node.
/// The Exact and location adapters use their owners' canonical forms. Each
/// implementation refuses unsupported types and checks authority before
/// returning the original type. An adapter writes exactly one value.
pub trait ResultLeaf<T> {
    /// Write the checked leaf into the call's canonical response writer.
    fn write<S: Sink + ?Sized>(&self, value: &T, writer: &mut Writer<'_, S>) -> WireResult<()>;

    /// Reconstruct the checked leaf from its admitted JSON member.
    fn read(&self, value: NodeRef<'_>, scope: &mut ResultReadScope<'_>) -> WireResult<T>;
}

/// Static names authorized by the owner of one native invariant.
pub struct FaultIdentity {
    /// The stage that raises this invariant.
    pub stage: &'static str,
    /// The exact invariant name registered under the stage.
    pub invariant: &'static str,
    /// The allowed named payload keys for this invariant.
    pub fields: &'static [&'static str],
    /// Whether this invariant carries a checked kernel cause.
    pub kernel_cause: bool,
}

/// The trusted route's checked adapters. Unknown owners fail closed.
pub trait ResultOwners:
    ResultLeaf<Value>
    + ResultLeaf<ValueLoss>
    + ResultLeaf<ExpressionLocation>
    + ResultLeaf<Location>
    + ResultLeaf<NodeKey>
    + ResultLeaf<Stop>
    + ResultLeaf<filament_exact::StopRecord>
    + ResultLeaf<CheckedInvariantCause>
    + ResultLeaf<FamilyResult>
    + ResultLeaf<InputRefusal>
    + ResultLeaf<CallAdmissionFailure>
    + ResultLeaf<EnvironmentFailure>
    + ResultLeaf<SuppliedStop>
    + ResultLeaf<UnsupportedHelperStop>
    + ResultLeaf<UnsupportedEntry>
{
    /// Resolve an exact pair to existing static identifiers and field keys.
    /// The registry is supplied by the receiver's admitted owners.
    fn fault_identity(&self, stage: &str, invariant: &str) -> Option<FaultIdentity>;
}

/// The caller-held scope for retained result metadata that has no native lease.
///
/// Keep the lease through use of the reconstructed result. A failed result
/// decode rolls back only reservations made during that decode. Exact values
/// with embedded leases use their existing owner independently.
pub struct ResultReadScope<'a> {
    bounds: &'a Bounds,
    metadata: &'a mut StorageLease,
}

impl<'a> ResultReadScope<'a> {
    /// Use the caller's existing value bounds and retained-output lease.
    pub fn new(bounds: &'a Bounds, metadata: &'a mut StorageLease) -> Self {
        Self { bounds, metadata }
    }

    /// The existing result-side bounds, including cancellation.
    pub fn bounds(&self) -> &Bounds {
        self.bounds
    }

    /// Reserve retained inline metadata before constructing its allocation.
    /// Owners use this only for allocations that do not retain their own lease.
    pub fn retain_bytes(&mut self, bytes: usize) -> WireResult<()> {
        self.bounds.poll()?;
        let total = self
            .metadata
            .bytes()
            .checked_add(filament_exact::length_amount(bytes))
            .ok_or_else(capacity)?;
        Ok(self.metadata.resize(total)?)
    }

    fn list<T>(&mut self, count: usize) -> WireResult<Vec<T>> {
        let bytes = Layout::array::<T>(count).map_err(|_| capacity())?.size();
        self.retain_bytes(bytes)?;
        let mut values = Vec::new();
        values
            .try_reserve_exact(count)
            .map_err(|_| allocation(bytes))?;
        Ok(values)
    }

    fn boxed<T>(&mut self, value: T) -> WireResult<Box<T>> {
        self.retain_bytes(core::mem::size_of::<T>())?;
        Ok(Box::new(value))
    }

    fn copy_text(&mut self, value: &str) -> WireResult<String> {
        self.bounds.check(
            filament_exact::LimitKind::TextInputBytes,
            filament_exact::length_amount(value.len()),
        )?;
        self.retain_bytes(value.len())?;
        let mut retained = String::new();
        retained
            .try_reserve_exact(value.len())
            .map_err(|_| allocation(value.len()))?;
        retained.push_str(value);
        Ok(retained)
    }
}

fn capacity() -> ResultWireError {
    Stop::Physical(PhysicalStop::Capacity {
        requested: Needed::Unrepresentable,
    })
    .into()
}

fn allocation(requested_bytes: usize) -> ResultWireError {
    Stop::Physical(PhysicalStop::Allocation { requested_bytes }).into()
}

/// Write one result member into the PL-3 canonical JSON writer.
#[implements("FSL-FR-1059-AC-3")]
pub fn write_result<S: Sink + ?Sized>(
    result: &Result<Evaluation, CallFailure>,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    writer.string(VERSION)?;
    match result {
        Ok(value) => {
            writer.string("evaluation")?;
            evaluation::write(value, owners, writer)?;
        }
        Err(failure) => {
            writer.string("call-failure")?;
            failure::write(failure, owners, writer)?;
        }
    }
    Ok(writer.end_array()?)
}

/// Decode one result member of an already validated and correlated PL-3 frame.
/// A returned call failure is part of the result. Wire failure publishes none.
#[implements("FSL-FR-1059-AC-3", "FSL-FR-1059-AC-4")]
pub fn read_result(
    node: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<Result<Evaluation, CallFailure>> {
    let original = scope.metadata.bytes();
    let decoded = (|| {
        scope.bounds.poll()?;
        let [version, kind, payload] = fields(node)?;
        if text(version)? != VERSION {
            return Err(ResultWireError::Invalid);
        }
        let result = match text(kind)? {
            "evaluation" => Ok(evaluation::read(payload, owners, scope)?),
            "call-failure" => Err(failure::read(payload, owners, scope)?),
            _ => return Err(ResultWireError::Invalid),
        };
        scope.bounds.poll()?;
        Ok(result)
    })();
    if decoded.is_err() {
        scope.metadata.resize(original)?;
    }
    decoded
}

pub(super) fn array(node: NodeRef<'_>) -> WireResult<Items<'_>> {
    match node.node() {
        Node::Array(items) => Ok(items),
        _ => Err(ResultWireError::Invalid),
    }
}

pub(super) fn fields<const N: usize>(node: NodeRef<'_>) -> WireResult<[NodeRef<'_>; N]> {
    let mut items = array(node)?;
    if items.len() != N {
        return Err(ResultWireError::Invalid);
    }
    let mut result = [node; N];
    for field in &mut result {
        *field = items.next().ok_or(ResultWireError::Invalid)?;
    }
    Ok(result)
}

pub(super) fn text(node: NodeRef<'_>) -> WireResult<&str> {
    match node.node() {
        Node::String(text) => Ok(text),
        _ => Err(ResultWireError::Invalid),
    }
}

pub(super) fn count(node: NodeRef<'_>) -> WireResult<u64> {
    let text = text(node)?;
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(ResultWireError::Invalid);
    }
    text.parse().map_err(|_| ResultWireError::Invalid)
}

pub(super) fn write_count<S: Sink + ?Sized>(
    writer: &mut Writer<'_, S>,
    mut count: u64,
) -> WireResult<()> {
    let mut digits = [0; 20];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + u8::try_from(count % 10).map_err(|_| ResultWireError::Invalid)?;
        count /= 10;
        if count == 0 {
            break;
        }
    }
    let text = core::str::from_utf8(&digits[start..]).map_err(|_| ResultWireError::Invalid)?;
    Ok(writer.string(text)?)
}

pub(super) fn write_optional<T, S: Sink + ?Sized>(
    value: Option<&T>,
    owner: &impl ResultLeaf<T>,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    match value {
        Some(value) => owner.write(value, writer),
        None => Ok(writer.null()?),
    }
}

pub(super) fn read_optional<T>(
    node: NodeRef<'_>,
    owner: &impl ResultLeaf<T>,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<Option<T>> {
    match node.node() {
        Node::Null => Ok(None),
        _ => owner.read(node, scope).map(Some),
    }
}
