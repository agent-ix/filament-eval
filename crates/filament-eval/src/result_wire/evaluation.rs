// SPDX-License-Identifier: AGPL-3.0-or-later
//! The native evaluation outcome, ordered losses and evaluator stop metadata.

use filament_canonical::{NodeRef, Sink, Writer};
use filament_exact::{Outcome, StopRecord as CommonStop, Value};
use filament_semantic_value::loss::LocatedLoss;

use crate::{Evaluation, FamilyOutcome, FamilyResult, FrameRecord, StopRecord, MAX_STACK_FRAMES};

use super::{
    array, count, fields, read_optional, text, write_count, write_optional, ResultLeaf,
    ResultOwners, ResultReadScope, ResultWireError, WireResult,
};

pub(super) fn write<S: Sink + ?Sized>(
    value: &Evaluation,
    owners: &impl ResultOwners,
    writer: &mut Writer<'_, S>,
) -> WireResult<()> {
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
    Ok(Evaluation {
        outcome,
        location,
        losses,
        stop,
        peak_live_occurrences: count(peak)?,
    })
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
    if stop.frames.len() > MAX_STACK_FRAMES {
        return Err(ResultWireError::Invalid);
    }
    writer.begin_array()?;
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
    let [location, frames, depth, steps, common] = fields(node)?;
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
    if let Some(common) = &canonical {
        if common.steps.is_some_and(|recorded| recorded != steps) || common.location != location {
            return Err(ResultWireError::Invalid);
        }
    }
    Ok(StopRecord {
        location,
        frames,
        depth,
        steps,
        canonical,
    })
}
