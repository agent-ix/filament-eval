// SPDX-License-Identifier: AGPL-3.0-or-later
//! The native evaluation outcome, ordered losses and evaluator stop metadata.

use filament_canonical::{NodeRef, Sink, Writer};
use filament_exact::{LimitKind, Outcome, Stop, StopRecord as CommonStop, Value};
use filament_semantic_value::loss::LocatedLoss;

use crate::{Evaluation, FamilyOutcome, FamilyResult, FrameRecord, StopRecord, MAX_STACK_FRAMES};

use super::{
    array, count, fields, read_optional, text, write_count, write_optional, ResultOwners,
    ResultReadScope, ResultWireError, WireResult,
};

pub(super) fn write<S: Sink + ?Sized>(
    value: &Evaluation,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    verify(value)?;
    writer.begin_array()?;
    writer.begin_array()?;
    match &value.outcome {
        FamilyOutcome::Evaluated(Outcome::Completed(value)) => {
            writer.string("completed")?;
            owners.write(value, writer)?;
        }
        FamilyOutcome::Evaluated(Outcome::Stopped(stop)) => {
            writer.string("stopped")?;
            owners.write(stop, writer)?;
        }
        FamilyOutcome::FamilyEvaluated(outcome) => {
            writer.string(family_tag(outcome))?;
            owners.write(outcome, writer)?;
        }
        #[cfg(seam_probe)]
        FamilyOutcome::__SeamProbe => return Err(ResultWireError::UnsupportedOwner),
    }
    writer.end_array()?;
    write_optional(value.location.as_ref(), owners, writer)?;
    writer.begin_array()?;
    for loss in &value.losses {
        writer.begin_array()?;
        owners.write(&loss.location, writer)?;
        owners.write(&loss.loss, writer)?;
        writer.end_array()?;
    }
    writer.end_array()?;
    match &value.stop {
        Some(stop) => write_stop(stop, owners, writer)?,
        None => writer.null()?,
    }
    write_count(writer, value.peak_live_occurrences)?;
    Ok(writer.end_array()?)
}

pub(super) fn read(
    node: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<Evaluation> {
    let [outcome, location, losses, stop, peak] = fields(node)?;
    let [case, payload] = fields(outcome)?;
    let outcome_tag = text(case)?;
    let outcome: FamilyOutcome<Value> = match outcome_tag {
        "completed" => FamilyOutcome::Evaluated(Outcome::Completed(owners.read(payload, scope)?)),
        "stopped" => FamilyOutcome::Evaluated(Outcome::Stopped(owners.read(payload, scope)?)),
        "family-refused" | "family-undefined" | "family-incomplete" => {
            let native = owners.read(payload, scope)?;
            if family_tag(&native) != outcome_tag {
                return Err(ResultWireError::Invalid);
            }
            FamilyOutcome::FamilyEvaluated(native)
        }
        _ => return Err(ResultWireError::Invalid),
    };
    let location = read_optional(location, owners, scope)?;
    let entries = array(losses)?;
    let mut losses = scope.list(entries.len())?;
    for entry in entries {
        scope.bounds().poll()?;
        let [location, loss] = fields(entry)?;
        losses.push(LocatedLoss {
            location: owners.read(location, scope)?,
            loss: owners.read(loss, scope)?,
        });
    }
    let stop = if matches!(stop.node(), filament_canonical::Node::Null) {
        None
    } else {
        let stop = read_stop(stop, owners, scope)?;
        Some(scope.boxed(stop)?)
    };
    let evaluation = Evaluation {
        outcome,
        location,
        losses,
        stop,
        peak_live_occurrences: count(peak)?,
    };
    verify(&evaluation)?;
    if let Some(stop) = &evaluation.stop {
        verify_frame_identities(stop, scope)?;
    }
    Ok(evaluation)
}

fn verify(value: &Evaluation) -> WireResult<()> {
    let completed = matches!(
        &value.outcome,
        FamilyOutcome::Evaluated(Outcome::Completed(_))
    );
    if (completed && (value.location.is_some() || value.stop.is_some()))
        || (!completed && !value.losses.is_empty())
    {
        return Err(ResultWireError::Invalid);
    }

    let native_stop = crate::exec::kernel_stop(&value.outcome);
    let expected = native_stop.and_then(crate::exec::common_kernel_stop);
    let common = value
        .stop
        .as_deref()
        .and_then(|stop| stop.canonical.as_ref());
    match (expected, common) {
        (None, None) => {}
        (Some(expected), Some(common))
            if expected.cause == common.cause
                && expected.setting == common.setting
                && expected.bound == common.bound
                && expected.needed == common.needed => {}
        _ => return Err(ResultWireError::Invalid),
    }
    if let Some(stop) = &value.stop {
        if stop.steps == 0
            && (!matches!(
                native_stop,
                Some(Stop::ValueLimit {
                    limit: LimitKind::LiveOccurrences,
                    ..
                })
            ) || stop.depth != 0
                || !stop.frames.is_empty())
        {
            return Err(ResultWireError::Invalid);
        }
        verify_stop_shape(stop)?;
    }
    Ok(())
}

fn verify_stop_shape(stop: &StopRecord) -> WireResult<()> {
    if stop.frames.len() > MAX_STACK_FRAMES
        || filament_exact::length_amount(stop.frames.len().saturating_sub(1))
            > u64::from(stop.depth)
    {
        return Err(ResultWireError::Invalid);
    }
    if let Some(common) = &stop.canonical {
        if common.location != stop.location
            || common.steps != Some(stop.steps)
            || common.position.is_some()
            || common.call_stack.len() != stop.frames.len()
        {
            return Err(ResultWireError::Invalid);
        }
        for (common, frame) in common.call_stack.iter().zip(stop.frames.iter().rev()) {
            if common.location != frame.site
                || (frame.callee.is_none() != (common.callee == "<expression>"))
            {
                return Err(ResultWireError::Invalid);
            }
        }
    }
    Ok(())
}

fn verify_frame_identities(stop: &StopRecord, scope: &ResultReadScope<'_>) -> WireResult<()> {
    if let Some(common) = &stop.canonical {
        for (common, frame) in common.call_stack.iter().zip(stop.frames.iter().rev()) {
            if let Some(node) = &frame.callee {
                if common.callee == "<unrendered-frame>" {
                    continue;
                }
                let spelling = node.to_identity_text(scope.bounds(), scope.storage())?;
                if common.callee != spelling.as_str() {
                    return Err(ResultWireError::Invalid);
                }
            }
        }
    }
    Ok(())
}

fn family_tag(value: &FamilyResult) -> &'static str {
    match value {
        FamilyResult::Refused(_) => "family-refused",
        FamilyResult::Undefined(_) => "family-undefined",
        FamilyResult::Incomplete(_) => "family-incomplete",
    }
}

fn write_stop<S: Sink + ?Sized>(
    stop: &StopRecord,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
    writer.begin_array()?;
    match stop.operation {
        Some(operation) => {
            let identity = owners
                .operation_identity(operation)
                .filter(|identity| *identity == operation)
                .ok_or(ResultWireError::UnsupportedOwner)?;
            writer.string(identity)?;
        }
        None => writer.null()?,
    }
    write_optional(stop.location.as_ref(), owners, writer)?;
    writer.begin_array()?;
    for frame in &stop.frames {
        writer.begin_array()?;
        write_optional(frame.callee.as_ref(), owners, writer)?;
        write_optional(frame.site.as_ref(), owners, writer)?;
        writer.end_array()?;
    }
    writer.end_array()?;
    write_count(writer, u64::from(stop.depth))?;
    write_count(writer, stop.steps)?;
    write_optional(stop.canonical.as_ref(), owners, writer)?;
    Ok(writer.end_array()?)
}

fn read_stop(
    node: NodeRef<'_>,
    owners: &impl ResultOwners,
    scope: &mut ResultReadScope<'_>,
) -> WireResult<StopRecord> {
    let [operation, location, frames, depth, steps, common] = fields(node)?;
    let operation = if matches!(operation.node(), filament_canonical::Node::Null) {
        None
    } else {
        let spelling = text(operation)?;
        Some(
            owners
                .operation_identity(spelling)
                .filter(|identity| *identity == spelling)
                .ok_or(ResultWireError::UnsupportedOwner)?,
        )
    };
    let location = read_optional(location, owners, scope)?;
    let depth = u32::try_from(count(depth)?).map_err(|_| ResultWireError::Invalid)?;
    let steps = count(steps)?;
    let entries = array(frames)?;
    if entries.len() > MAX_STACK_FRAMES {
        return Err(ResultWireError::Invalid);
    }
    let mut frames = scope.list(entries.len())?;
    for frame in entries {
        scope.bounds().poll()?;
        let [callee, site] = fields(frame)?;
        frames.push(FrameRecord {
            callee: read_optional(callee, owners, scope)?,
            site: read_optional(site, owners, scope)?,
        });
    }
    let canonical: Option<CommonStop> = read_optional(common, owners, scope)?;
    Ok(StopRecord {
        operation,
        location,
        frames,
        depth,
        steps,
        canonical,
    })
}
