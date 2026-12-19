// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two recursive clock records of a checked timed model, a guard part and
//! a collection write, at any depth (FSL FR-356).
#![cfg(feature = "construct")]

mod common;

use std::fmt::{self, Write as _};

use filament_checked::construct;
use filament_checked::model::task::ClockOp;
use filament_checked::model::timed::{
    CheckedClockConstraint, CheckedClockFamily, CheckedClockGuardPart, CheckedClockWritten,
    CheckedTimedPredicate, ClockElementBinding, ClockId, ClockSlotRef,
};
use filament_exact::{CollectionKind, Rational};
use ix_trace_rs::trace;

const DEPTH: usize = 100_000;

fn on_small_stack(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(run)
        .expect("a thread")
        .join()
        .expect("the nest is walked from the heap");
}

fn part(families: Vec<Vec<CheckedClockGuardPart>>) -> CheckedClockGuardPart {
    construct::checked_clock_guard_part(
        None,
        vec![],
        vec![],
        vec![],
        vec![],
        false,
        vec![],
        families
            .into_iter()
            .map(|parts| construct::checked_clock_family(vec![], true, parts))
            .collect(),
    )
}

/// Guard parts `DEPTH` families deep.
fn deep_part() -> CheckedClockGuardPart {
    (0..DEPTH).fold(part(vec![]), |inner, _| {
        part(vec![vec![part(vec![]), inner], vec![]])
    })
}

/// A write `DEPTH` levels deep over `leaf`, through every nesting variant.
fn deep_written(leaf: &str) -> CheckedClockWritten {
    use CheckedClockWritten as Written;
    let element = || Written::Element("e".to_owned());
    (0..DEPTH).fold(Written::Element(leaf.to_owned()), |inner, level| {
        let inner = Box::new(inner);
        match level % 6 {
            0 => Written::Filter(inner),
            1 => Written::Flatten(inner),
            2 => Written::Convert(inner),
            3 => Written::Map {
                source: inner,
                body: Box::new(element()),
            },
            4 => Written::Map {
                source: Box::new(element()),
                body: inner,
            },
            _ => Written::Literal {
                kind: CollectionKind::Set,
                occurrences: vec![element(), *inner],
            },
        }
    })
}

#[trace("FR-356-AC-8")]
#[test]
fn a_deep_guard_part_drops_on_a_small_stack() {
    on_small_stack(|| drop(deep_part()));
}

#[trace("FR-356-AC-8")]
#[test]
fn a_deep_collection_write_drops_on_a_small_stack() {
    on_small_stack(|| drop(deep_written("leaf")));
}

/// The six `Debug` forms of a value.
fn forms(value: &dyn fmt::Debug) -> [String; 6] {
    [
        format!("{value:?}"),
        format!("{value:#?}"),
        format!("{value:x?}"),
        format!("{value:X?}"),
        format!("{value:#x?}"),
        format!("{value:#X?}"),
    ]
}

/// A sink that takes `0` more bytes, then refuses.
struct Bounded(usize, String);

impl fmt::Write for Bounded {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = text.len().min(self.0);
        self.1.push_str(&text[..end]);
        self.0 -= end;
        if end < text.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// `actual` writes every form `prior` derives, once `Prior` is dropped from
/// the names, and stops with the same prefix when its sink refuses.
fn writes_as_derived(actual: &dyn fmt::Debug, prior: &dyn fmt::Debug) {
    let expected = forms(prior).map(|text| text.replace("Prior", ""));
    assert_eq!(forms(actual), expected);
    let end = expected[0].len() - 1;
    for limit in [0, 1.min(end), 17.min(end), end] {
        let mut sink = Bounded(limit, String::new());
        assert!(write!(sink, "{actual:?}").is_err());
        assert_eq!(sink.1, expected[0][..limit]);
    }
}

#[derive(Debug)]
#[allow(dead_code, reason = "read by the derived Debug oracle")]
struct PriorCheckedClockGuardPart<'a> {
    data: Option<&'a CheckedTimedPredicate>,
    presences: &'a [(ClockId, bool)],
    element_presences: &'a [(ClockId, ClockElementBinding, bool)],
    elements: &'a [ClockElementBinding],
    binders: &'a [ClockElementBinding],
    empty_collection_branch: bool,
    clocks: &'a [CheckedClockConstraint],
    families: Vec<PriorCheckedClockFamily<'a>>,
}

#[derive(Debug)]
#[allow(dead_code, reason = "read by the derived Debug oracle")]
struct PriorCheckedClockFamily<'a> {
    path: &'a [String],
    each: bool,
    parts: Vec<PriorCheckedClockGuardPart<'a>>,
}

fn prior_part(part: &CheckedClockGuardPart) -> PriorCheckedClockGuardPart<'_> {
    PriorCheckedClockGuardPart {
        data: part.data(),
        presences: part.presences(),
        element_presences: part.element_presences(),
        elements: part.elements(),
        binders: part.binders(),
        empty_collection_branch: part.empty_collection_branch(),
        clocks: part.clocks(),
        families: part.families().iter().map(prior_family).collect(),
    }
}

fn prior_family(family: &CheckedClockFamily) -> PriorCheckedClockFamily<'_> {
    PriorCheckedClockFamily {
        path: family.path(),
        each: family.each(),
        parts: family.parts().iter().map(prior_part).collect(),
    }
}

/// A part with every field filled, over two families.
fn filled_part() -> CheckedClockGuardPart {
    let binding = construct::clock_element_binding(
        "item".to_owned(),
        vec!["items".to_owned()],
        ClockSlotRef::Held(17),
    );
    let clock = construct::checked_clock_constraint(
        ClockId::from_index(255),
        vec![],
        vec![ClockSlotRef::Family],
        Some(binding.clone()),
        ClockOp::LessOrEqual,
        common::rational(26),
        Some(10),
    );
    let families = vec![
        construct::checked_clock_family(vec!["items".to_owned()], true, vec![part(vec![])]),
        construct::checked_clock_family(vec![], false, vec![]),
    ];
    construct::checked_clock_guard_part(
        Some(construct::checked_timed_predicate(
            vec![],
            None,
            None,
            true,
            31,
        )),
        vec![(ClockId::from_index(11), true)],
        vec![(ClockId::from_index(12), binding.clone(), false)],
        vec![binding.clone()],
        vec![binding],
        true,
        vec![clock],
        families,
    )
}

#[trace("FR-356-AC-14")]
#[test]
fn a_guard_part_and_a_family_format_as_derive_does() {
    let value = filled_part();
    writes_as_derived(&value, &prior_part(&value));
    for family in value.families() {
        writes_as_derived(family, &prior_family(family));
    }
}

#[derive(Debug)]
#[allow(dead_code, reason = "read by the derived Debug oracle")]
enum Mirror {
    Field {
        field: String,
        pre: bool,
    },
    Element(String),
    Fresh(Vec<(ClockId, Rational)>),
    Literal {
        kind: CollectionKind,
        occurrences: Vec<Mirror>,
    },
    Filter(Box<Mirror>),
    Flatten(Box<Mirror>),
    Convert(Box<Mirror>),
    Map {
        source: Box<Mirror>,
        body: Box<Mirror>,
    },
}

fn mirror(written: &CheckedClockWritten) -> Mirror {
    use CheckedClockWritten as Written;
    let boxed = |inner: &CheckedClockWritten| Box::new(mirror(inner));
    match written {
        Written::Field { field, pre } => Mirror::Field {
            field: field.clone(),
            pre: *pre,
        },
        Written::Element(name) => Mirror::Element(name.clone()),
        Written::Fresh(clocks) => Mirror::Fresh(
            clocks
                .iter()
                .map(|(id, rate)| {
                    (
                        *id,
                        rate.checked_copy(&common::bounds(), &common::storage())
                            .expect("a copy"),
                    )
                })
                .collect(),
        ),
        Written::Literal { kind, occurrences } => Mirror::Literal {
            kind: *kind,
            occurrences: occurrences.iter().map(mirror).collect(),
        },
        Written::Filter(source) => Mirror::Filter(boxed(source)),
        Written::Flatten(source) => Mirror::Flatten(boxed(source)),
        Written::Convert(source) => Mirror::Convert(boxed(source)),
        Written::Map { source, body } => Mirror::Map {
            source: boxed(source),
            body: boxed(body),
        },
    }
}

/// Every variant at the root and below each nesting variant, and writes that
/// differ from each other in one member.
fn writes() -> Vec<CheckedClockWritten> {
    use CheckedClockWritten as Written;
    let leaves = || {
        vec![
            Written::Field {
                field: "a".to_owned(),
                pre: true,
            },
            Written::Field {
                field: "a".to_owned(),
                pre: false,
            },
            Written::Element("e".to_owned()),
            Written::Element("f".to_owned()),
            Written::Fresh(vec![]),
            Written::Fresh(vec![(ClockId::from_index(10), common::rational(26))]),
        ]
    };
    let mut all = leaves();
    for index in 0..leaves().len() {
        let leaf = || leaves().swap_remove(index);
        let other = || leaves().swap_remove((index + 1) % leaves().len());
        let inner = || Box::new(leaf());
        all.extend([
            Written::Filter(inner()),
            Written::Flatten(inner()),
            Written::Convert(inner()),
            Written::Map {
                source: inner(),
                body: Box::new(other()),
            },
            Written::Literal {
                kind: CollectionKind::Set,
                occurrences: vec![leaf(), Written::Filter(inner()), other()],
            },
            Written::Literal {
                kind: CollectionKind::Sequence,
                occurrences: vec![leaf()],
            },
        ]);
    }
    all.push(Written::Literal {
        kind: CollectionKind::Set,
        occurrences: vec![],
    });
    all
}

#[trace("FR-356-AC-14")]
#[test]
fn a_collection_write_formats_as_derive_does_and_differs_by_member() {
    let all = writes();
    for (index, written) in all.iter().enumerate() {
        writes_as_derived(written, &mirror(written));
        // Writes that differ in one member write different text.
        for (other_index, other) in all.iter().enumerate() {
            assert_eq!(forms(written) == forms(other), index == other_index);
        }
    }
}

/// Counts the names written.
#[derive(Default)]
struct Names(usize, usize);

impl fmt::Write for Names {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 += usize::from(text == "CheckedClockGuardPart");
        self.1 += usize::from(text == "Filter");
        Ok(())
    }
}

#[trace("FR-356-AC-14")]
#[test]
fn deep_clock_records_format_on_a_small_stack() {
    on_small_stack(|| {
        let mut names = Names::default();
        write!(names, "{:?}", deep_part()).expect("a counting sink");
        assert_eq!(names.0, 2 * DEPTH + 1);

        let written = deep_written("leaf");
        write!(names, "{written:?}").expect("a counting sink");
        assert_eq!(names.1, DEPTH.div_ceil(6));
    });
}
