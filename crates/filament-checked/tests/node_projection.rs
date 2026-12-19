// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exhaustive FR-400-AC-11 projection of the canonical operation vocabulary.

mod common;

use std::sync::Arc;

use filament_checked::key::DeclarationKey;
use filament_checked::node::{
    Arithmetic, AuthoredBound, CaseArm, CheckedLiteral, Connective, ConnectiveOrigin, EndSide,
    IndexedKind, IntegerDivisionOperator, OrderedKind, RecordField, RecordSlot, Visit,
};
use filament_checked::{NodeChildIds, NodeKind, NodeRead};
use filament_exact::{
    ArithmeticOperator, CollectionKind, CollectionType, DecimalType, Integer, IntegerInterval,
    MapType, OrderingOperator, PathSegment, RationalDomain, RoundingMode, StorageBox, Value,
    ValueType,
};
use filament_semantic_value::absence::AbsenceMode;
use filament_semantic_value::declaration::{
    EqualityOperand, EqualityOperator, FieldRef, TypeEnvironment,
};
use filament_semantic_value::enumeration::EnumMemberIndex;
use ix_trace_rs::trace;

fn interval(low: i64, high: i64) -> IntegerInterval {
    IntegerInterval::construct(
        Integer::from(low),
        Integer::from(high),
        &common::bounds(),
        &common::storage(),
    )
    .expect("a non-empty interval")
}

fn rational() -> RationalDomain {
    RationalDomain::construct(
        interval(-2, 3),
        interval(1, 3),
        &common::bounds(),
        &common::storage(),
    )
    .expect("a rational domain")
}

fn decimal() -> DecimalType {
    DecimalType::from_bounds(
        Integer::from(-2_i64),
        Integer::from(3_i64),
        0,
        2,
        RoundingMode::Exact,
        &common::bounds(),
        &common::storage(),
    )
    .expect("a decimal type within bounds")
    .expect("a well-formed decimal type")
}

fn sequence_of_booleans() -> CollectionType {
    CollectionType::new(CollectionKind::Sequence, ValueType::Boolean, None)
}

/// One case per operation variant: the operation and its operands in
/// evaluation order.
fn every_operation() -> Vec<(NodeKind<usize>, Vec<usize>)> {
    let (bounds, storage) = (common::bounds(), common::storage());
    let key = common::node_key("fixture", "node", 0);
    let tuple_declaration = common::node_key("fixture", "tuple", 0);
    let declaration = DeclarationKey {
        package: "fixture".into(),
        node: "object".into(),
    };
    let effective = common::effective("fixture", "object");
    let field = FieldRef::new(effective.clone(), "total");
    let record_field = RecordField::new(key.clone(), "total");
    let map_type = MapType::new(ValueType::Integer, ValueType::Boolean, None).unwrap();
    let equality = TypeEnvironment::default()
        .check_equality(
            EqualityOperator::Equal,
            EqualityOperand::typed(ValueType::Boolean),
            EqualityOperand::typed(ValueType::Boolean),
            &EnumMemberIndex::default(),
            &bounds,
            &storage,
        )
        .unwrap();
    let bound = AuthoredBound {
        maximum: 3,
        label: "three".into(),
        population: declaration.clone(),
    };

    // Each entry is a distinct variant. Operand ids are unique within each
    // operation so the observed sequence detects swaps, omissions and copies.
    vec![
        (
            NodeKind::Literal(CheckedLiteral(Value::Boolean(true))),
            vec![],
        ),
        (NodeKind::Coerce(1, interval(-2, 3)), vec![1]),
        (NodeKind::Local(7), vec![]),
        (
            NodeKind::Let {
                slot: 7,
                name: "k".to_owned(),
                value: 1,
                body: 2,
            },
            vec![1, 2],
        ),
        (
            NodeKind::If {
                condition: 1,
                then: 2,
                otherwise: 3,
            },
            vec![1, 2, 3],
        ),
        (NodeKind::Arithmetic(Arithmetic::Add, 1, 2), vec![1, 2]),
        (
            NodeKind::IntegerDivision {
                operator: IntegerDivisionOperator::Mod,
                selection: None,
                left: 1,
                right: 2,
            },
            vec![1, 2],
        ),
        (NodeKind::Negate(1), vec![1]),
        (NodeKind::QuantityNegate(1), vec![1]),
        (NodeKind::QuantityPower(1, 2), vec![1, 2]),
        (
            NodeKind::Divide {
                left: 1,
                right: 2,
                domain: rational(),
            },
            vec![1, 2],
        ),
        (
            NodeKind::Rational {
                operator: ArithmeticOperator::Add,
                left: 1,
                right: 2,
                domain: rational(),
            },
            vec![1, 2],
        ),
        (NodeKind::RationalNegate(1, rational()), vec![1]),
        (
            NodeKind::Decimal {
                operator: ArithmeticOperator::Add,
                left: 1,
                right: 2,
                target: decimal(),
            },
            vec![1, 2],
        ),
        (NodeKind::DecimalNegate(1, decimal()), vec![1]),
        (
            NodeKind::Ieee(ArithmeticOperator::Add, RoundingMode::Exact, 1, 2),
            vec![1, 2],
        ),
        (NodeKind::IeeeSquareRoot(RoundingMode::Exact, 1), vec![1]),
        (
            NodeKind::IeeeFloat32Fma(RoundingMode::TowardZero, 1, 2, 3),
            vec![1, 2, 3],
        ),
        (
            NodeKind::IeeeFloat64Fma(RoundingMode::NearestEven, 1, 2, 3),
            vec![1, 2, 3],
        ),
        (
            NodeKind::Quantity(ArithmeticOperator::Add, 1, 2),
            vec![1, 2],
        ),
        (
            NodeKind::QuantityScale {
                quantity: 1,
                factor: 2,
            },
            vec![1, 2],
        ),
        (
            NodeKind::QuantityScaleDiv {
                quantity: 1,
                factor: 2,
            },
            vec![1, 2],
        ),
        (NodeKind::ConvertDecimal(1, decimal()), vec![1]),
        (
            NodeKind::Order(OrderingOperator::Less, OrderedKind::Integers, 1, 2),
            vec![1, 2],
        ),
        (
            NodeKind::Equality(EqualityOperator::Equal, Arc::new(equality), 1, 2),
            vec![1, 2],
        ),
        (NodeKind::IeeeNumericEquality(1, 2), vec![1, 2]),
        (
            NodeKind::IeeeTotalOrder(OrderedKind::Float, 1, 2),
            vec![1, 2],
        ),
        (NodeKind::IeeeBitIdentical(1, 2), vec![1, 2]),
        (
            NodeKind::Connective(Connective::And, ConnectiveOrigin::Authored, 1, 2),
            vec![1, 2],
        ),
        (
            NodeKind::Connective(Connective::Implies, ConnectiveOrigin::Synthesized, 1, 2),
            vec![1, 2],
        ),
        (NodeKind::Not(1), vec![1]),
        (
            NodeKind::Field {
                operand: 1,
                field: record_field,
                optional: true,
            },
            vec![1],
        ),
        (
            NodeKind::TupleProject {
                operand: 1,
                declaration: tuple_declaration,
                position: 3,
            },
            vec![1],
        ),
        (
            NodeKind::Index {
                collection: 1,
                index: 2,
                kind: IndexedKind::Map,
            },
            vec![1, 2],
        ),
        (
            NodeKind::Attribute {
                reference: 1,
                field: field.clone(),
                optional: true,
                derefed: true,
            },
            vec![1],
        ),
        (
            NodeKind::Navigate {
                reference: 1,
                relationship: declaration.clone(),
                role: "source".into(),
                near: EndSide::Source,
                unique: true,
            },
            vec![1],
        ),
        (NodeKind::Present(1), vec![1]),
        (
            NodeKind::PlaceReference {
                reference: 1,
                place: key.clone(),
                slots: vec![2, 3],
            },
            vec![1, 2, 3],
        ),
        (
            NodeKind::PlacePresence {
                reference: 1,
                field: field.clone(),
                case: Some("clock".into()),
            },
            vec![1],
        ),
        (
            NodeKind::SlotPresence {
                reference: 1,
                field: field.clone(),
                all: true,
            },
            vec![1],
        ),
        (NodeKind::Value(1), vec![1]),
        (NodeKind::OptionSome(1), vec![1]),
        (
            NodeKind::Call {
                function: 9,
                arguments: vec![1, 2, 3],
            },
            vec![1, 2, 3],
        ),
        (
            NodeKind::ImportedCall {
                callee: key.clone(),
                function: 9,
                arguments: vec![1, 2],
            },
            vec![1, 2],
        ),
        (
            NodeKind::Tuple {
                declaration: key.clone(),
                arguments: vec![1, 2],
            },
            vec![1, 2],
        ),
        (
            NodeKind::Record {
                declaration: key.clone(),
                slots: vec![
                    RecordSlot::Absent,
                    RecordSlot::Present(1),
                    RecordSlot::Null,
                    RecordSlot::Present(2),
                ],
            },
            vec![1, 2],
        ),
        (
            NodeKind::Collection {
                collection_type: sequence_of_booleans(),
                elements: vec![1, 2],
            },
            vec![1, 2],
        ),
        (
            NodeKind::Map {
                map_type,
                entries: vec![(1, 2), (3, 4)],
            },
            vec![1, 2, 3, 4],
        ),
        (
            NodeKind::ConvertCollection {
                target: sequence_of_booleans(),
                operand: 1,
            },
            vec![1],
        ),
        (
            NodeKind::ConvertScalar(
                StorageBox::admitted(
                    EqualityOperand::typed(ValueType::Boolean),
                    &common::bounds(),
                    &common::storage(),
                )
                .expect("the operand is admitted"),
                1,
            ),
            vec![1],
        ),
        (NodeKind::ConvertText(ValueType::Integer, 1), vec![1]),
        (NodeKind::IeeeToRational(1, rational()), vec![1]),
        (
            NodeKind::Query {
                visit: Visit::Map,
                slot: 7,
                name: "x".to_owned(),
                source: 1,
                body: 2,
            },
            vec![1, 2],
        ),
        (NodeKind::Flatten(1), vec![1]),
        (
            NodeKind::Fold {
                accumulator: 7,
                binder: 8,
                accumulator_name: "acc".to_owned(),
                binder_name: "x".to_owned(),
                source: 1,
                step: 3,
                identity: Some(2),
            },
            vec![1, 2, 3],
        ),
        (NodeKind::Size(1), vec![1]),
        (NodeKind::Contains(1, 2), vec![1, 2]),
        (NodeKind::DropFirst(1), vec![1]),
        (NodeKind::RemoveOne(1, 2), vec![1, 2]),
        (NodeKind::AllInstances { population: 1 }, vec![1]),
        (
            NodeKind::Lookup {
                population: 1,
                reference: 2,
                absence: AbsenceMode::Refused,
            },
            vec![1, 2],
        ),
        (
            NodeKind::Dispatch {
                receiver: 1,
                table: 9,
                operation: 10,
                arguments: vec![2, 3],
            },
            vec![1, 2, 3],
        ),
        (NodeKind::Pre(1), vec![1]),
        (
            NodeKind::Reaches {
                source: 1,
                target: 2,
                edge: field,
            },
            vec![1, 2],
        ),
        (
            NodeKind::ReachesEnd {
                source: 1,
                target: 2,
                relationship: declaration.clone(),
                role: "source".into(),
                near: EndSide::Source,
                population: Some(bound),
            },
            vec![1, 2],
        ),
        (NodeKind::ProtocolReference { protocol: 4 }, vec![]),
        (
            NodeKind::StepRead {
                field: filament_checked::node::StepIdentityField::Delivery,
                protocol: 4,
                node: filament_checked::model::protocol::ProtocolNodeId::new(2),
            },
            vec![],
        ),
        (
            NodeKind::StepIdentityProject {
                operand: 1,
                member: filament_checked::node::StepIdentityMember::Index,
            },
            vec![1],
        ),
        (
            NodeKind::StepIdentityProject {
                operand: 2,
                member: filament_checked::node::StepIdentityMember::Message,
            },
            vec![2],
        ),
        (
            NodeKind::Case {
                scrutinee: 1,
                declaration: key.clone(),
                arms: vec![
                    CaseArm {
                        member: 0,
                        binders: vec![7],
                        names: vec!["r".to_owned()],
                        body: 2,
                    },
                    CaseArm {
                        member: 1,
                        binders: vec![],
                        names: vec![],
                        body: 3,
                    },
                ],
            },
            vec![1, 2, 3],
        ),
        (
            NodeKind::UnionValue {
                declaration: key,
                member: 2,
                arguments: vec![1, 2],
            },
            vec![1, 2],
        ),
        (
            NodeKind::PopulationObjects {
                population: declaration.clone(),
            },
            vec![],
        ),
        (
            NodeKind::NamedPopulation {
                population: declaration,
                members: vec![effective.clone()],
            },
            vec![],
        ),
        (
            NodeKind::History {
                reference: 1,
                object_type: effective,
                field: "past".into(),
            },
            vec![1],
        ),
        (
            NodeKind::Seq {
                slot: 7,
                name: "i".to_owned(),
                low: 1,
                high: 2,
                body: 3,
            },
            vec![1, 2, 3],
        ),
    ]
}

#[trace("FR-400-AC-11", "FSpec-FR-828-AC-1", "FSpec-FR-828-AC-9")]
#[test]
fn every_operation_projects_all_children_and_retains_metadata() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let cases = every_operation();
    assert_eq!(cases.len(), 75, "a canonical variant was omitted");
    for (stored, expected_children) in cases {
        let mut seen = Vec::new();
        let mut literal_reads = 0;
        let borrowed = stored
            .map_ref(
                |child| {
                    seen.push(*child);
                    *child + 100
                },
                |literal| {
                    literal_reads += 1;
                    &literal.0
                },
                &bounds,
                &storage,
            )
            .expect("a projection");
        assert_eq!(
            seen, expected_children,
            "operand sequence changed for {stored:?}"
        );
        assert_eq!(
            literal_reads,
            usize::from(matches!(stored, NodeKind::Literal(_)))
        );
        let restored = borrowed
            .map_ref(|child| child - 100, |literal| *literal, &bounds, &storage)
            .expect("a round trip");
        // The operation carries no equality, so compare it by its full debug
        // rendering against an identity projection of the stored operation.
        let identity = stored
            .map_ref(|child| *child, |literal| &literal.0, &bounds, &storage)
            .expect("an identity projection");
        assert_eq!(
            format!("{restored:?}"),
            format!("{identity:?}"),
            "metadata or operand changed for {stored:?}"
        );
    }
}

#[trace("FR-400-AC-29")]
#[test]
fn every_operation_iterates_its_operands_from_either_end() {
    for (stored, expected) in every_operation() {
        let front: Vec<_> = NodeChildIds::new(&stored).collect();
        assert_eq!(front, expected, "front order for {stored:?}");
        let back: Vec<_> = NodeChildIds::new(&stored).rev().collect();
        let reversed: Vec<_> = expected.iter().rev().copied().collect();
        assert_eq!(back, reversed, "back order for {stored:?}");

        let mut ids = NodeChildIds::new(&stored);
        let mut remaining: std::collections::VecDeque<_> = expected.into_iter().collect();
        let mut from_front = true;
        loop {
            assert_eq!(ids.len(), remaining.len(), "count for {stored:?}");
            let (actual, wanted) = if from_front {
                (ids.next(), remaining.pop_front())
            } else {
                (ids.next_back(), remaining.pop_back())
            };
            assert_eq!(actual, wanted, "alternating order for {stored:?}");
            if wanted.is_none() {
                break;
            }
            from_front = !from_front;
        }
    }
}

/// Trace: FR-400-AC-11
#[test]
fn root_read_path_is_the_plain_descriptor_type() {
    fn accepts_read(_: &NodeRead<'_, usize>) {}
    let value = Value::Boolean(true);
    let value_type = ValueType::Boolean;
    let location = filament_semantic_value::location::ExpressionLocation::root(
        filament_semantic_value::location::ExpressionOwner::Expression,
    );
    let read = NodeRead {
        operation: NodeKind::Literal(&value),
        value_type: &value_type,
        location: &location,
    };
    accepts_read(&read);
}

/// Trace: FR-400-AC-11
#[test]
fn imported_call_retains_the_structural_package_in_its_callee() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let path = |name: &str| vec![PathSegment::Text(name.into())];
    let first = filament_exact::NodeKey::construct(
        "first-package".into(),
        path("function"),
        0,
        &bounds,
        &storage,
    )
    .unwrap();
    let second = filament_exact::NodeKey::construct(
        "second-package".into(),
        path("function"),
        0,
        &bounds,
        &storage,
    )
    .unwrap();
    assert_ne!(first, second);

    let stored = NodeKind::<usize, ()>::ImportedCall {
        callee: first.clone(),
        function: 7,
        arguments: vec![1, 2],
    };
    let read = stored
        .map_ref(|child| *child + 10, |_| unreachable!(), &bounds, &storage)
        .expect("a projection");
    let NodeKind::ImportedCall {
        callee,
        function,
        arguments,
    } = read
    else {
        panic!("imported call changed operation");
    };
    assert_eq!(callee, first);
    assert_ne!(callee, second);
    assert_eq!(function, 7);
    assert_eq!(arguments, [11, 12]);
}

/// Trace: FR-400-AC-11
#[test]
fn convert_scalar_operand_is_refused_by_a_too_small_storage_budget() {
    let tight = filament_exact::StorageBudget::new(filament_exact::StorageClass::Workspace, 0);
    let refused = StorageBox::admitted(
        EqualityOperand::typed(ValueType::Boolean),
        &common::bounds(),
        &tight,
    );
    assert!(refused.is_err(), "admission must return the storage stop");
    assert_eq!(tight.live(), 0, "a refused admission retains no storage");
}

/// Trace: FR-400-AC-11
#[test]
fn convert_scalar_projection_shares_the_operand_lease() {
    let (bounds, storage) = (common::bounds(), common::storage());
    let operand = StorageBox::admitted(
        EqualityOperand::typed(ValueType::Boolean),
        &bounds,
        &storage,
    )
    .expect("the operand is admitted");
    let live = storage.live();
    assert!(live > 0, "the admitted operand holds a lease");
    let node: NodeKind<usize> = NodeKind::ConvertScalar(operand.clone(), 1);
    let first = node
        .map_ref(|child| *child, |literal| &literal.0, &bounds, &storage)
        .expect("a projection");
    let second = node
        .map_ref(|child| *child, |literal| &literal.0, &bounds, &storage)
        .expect("a projection");
    assert_eq!(storage.live(), live, "projection reserved more storage");
    drop((first, second));
    drop(node);
    assert_eq!(storage.live(), live, "the clone owns the one lease");
    drop(operand);
    assert_eq!(storage.live(), 0, "the lease follows the last owner");
}
