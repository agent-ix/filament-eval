// SPDX-License-Identifier: AGPL-3.0-or-later
//! Numeric nodes (S3): rational, decimal, IEEE, quantity and conversions.
//!
//! Numeric results and accounting limits are exercised through one caller
//! Cursor. Assertions focus on semantic outcomes and committed counters.

#[path = "support_family/numeric.rs"]
mod numeric;
#[path = "support/term.rs"]
mod term;

use filament_eval::FamilyOutcome;
use filament_exact::{ArithmeticOperator, LimitKind, Outcome, Refusal, Undefined};
use term::{big, evaluate, expression, Body, Package};

use numeric::{
    bool_result, divide, domain, rat, rational_literal, rational_negate, rational_op,
    rational_result, undefined, wide_domain,
};

fn run(
    body: Body,
    work_units: u64,
) -> (
    Result<filament_eval::Evaluation, filament_eval::CallFailure>,
    term::AccountingEvidence,
) {
    evaluate(
        &Package::new(Vec::new()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        work_units,
    )
}

fn rational_binary(
    operator: ArithmeticOperator,
    left: (i64, i64),
    right: (i64, i64),
    result: filament_exact::RationalDomain,
    work_units: u64,
) -> (
    Result<filament_eval::Evaluation, filament_eval::CallFailure>,
    term::AccountingEvidence,
) {
    let mut body = Body::new();
    let l = rational_literal(&mut body, rat(left.0, left.1), wide_domain());
    let r = rational_literal(&mut body, rat(right.0, right.1), wide_domain());
    rational_op(&mut body, operator, l, r, result);
    run(body, work_units)
}

#[test]
#[trace("FR-015-AC-9")]
fn rational_addition_commits_size_and_result_retention() {
    // 3/4 + 1/6 = 22/24 = 11/12.
    // operands: maxparts(3/4) = max(2, 3) = 3 and maxparts(1/6) = max(1, 3) = 3.
    // arithmetic: N = max(bits(3)+bits(6), bits(1)+bits(4)) + 1 = 6,
    //   D = bits(4)+bits(6) = 6, so 6.
    // normalize: 22/24 has bits 5 and 5.
    let (result, evidence) = rational_binary(
        ArithmeticOperator::Add,
        (3, 4),
        (1, 6),
        wide_domain(),
        1_000,
    );
    assert_eq!(
        rational_result(&result.expect("the sum evaluates")),
        Some(rat(11, 12))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 6);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn rational_subtraction_multiplication_and_division_use_their_own_arithmetic_size() {
    // 3/4 - 1/6 = 14/24 = 7/12; N = 6, D = 6; normalize 14/24 -> 5.
    let (result, evidence) = rational_binary(
        ArithmeticOperator::Subtract,
        (3, 4),
        (1, 6),
        wide_domain(),
        1_000,
    );
    assert_eq!(
        rational_result(&result.expect("the difference evaluates")),
        Some(rat(7, 12))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 6);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);

    // 2/3 * 3/4 = 6/12 = 1/2. operands: maxparts(2/3) = 2, maxparts(3/4) = 3.
    // N = bits(2)+bits(3) = 4, D = bits(3)+bits(4) = 5, so 5; normalize 6/12 -> 4.
    let (result, evidence) = rational_binary(
        ArithmeticOperator::Multiply,
        (2, 3),
        (3, 4),
        wide_domain(),
        1_000,
    );
    assert_eq!(
        rational_result(&result.expect("the product evaluates")),
        Some(rat(1, 2))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 5);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);

    // (2/3) / (3/4) = 8/9. N = bits(a)+bits(d) = 2+3 = 5, D = bits(b)+bits(c) = 2+2 = 4,
    // so 5; the unreduced quotient is 8/9: bits 4 and 4.
    let (result, evidence) = rational_binary(
        ArithmeticOperator::Divide,
        (2, 3),
        (3, 4),
        wide_domain(),
        1_000,
    );
    assert_eq!(
        rational_result(&result.expect("the quotient evaluates")),
        Some(rat(8, 9))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 5);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn rational_division_by_zero_is_undefined_without_result_retention() {
    // maxparts(1/2) = 2 and maxparts(0/1) = max(bits(0), bits(1)) = 1.
    let mut body = Body::new();
    let l = rational_literal(&mut body, rat(1, 2), wide_domain());
    let r = rational_literal(&mut body, rat(0, 1), wide_domain());
    let node = rational_op(&mut body, ArithmeticOperator::Divide, l, r, wide_domain());
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the quotient stops with an outcome");
    assert_eq!(undefined(&evaluation), Some(Undefined::DivisionByZero));
    assert_eq!(
        evaluation.location,
        Some(filament_semantic_value::location::ExpressionLocation::at(
            filament_semantic_value::location::ExpressionOwner::Expression,
            &[node.index()]
        ))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_rational_result_outside_its_domain_is_refused_before_the_retain() {
    // 3/4 + 1/6 = 11/12 does not lie in Rational[0, 0; 1, 100].
    let (result, evidence) = rational_binary(
        ArithmeticOperator::Add,
        (3, 4),
        (1, 6),
        domain(0, 0, 1, 100),
        1_000,
    );
    let evaluation = result.expect("the sum stops with an outcome");
    assert!(matches!(
        evaluation.outcome,
        FamilyOutcome::Evaluated(Outcome::Refused(Refusal::RationalOutOfDomain { .. }))
    ));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 6);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_denied_rational_compute_block_preserves_the_paid_prefix() {
    use filament_eval::{accounting::AccountingStop, CallFailure};
    use filament_exact::accounting_v2::{BulkPhase, Counter, EventKind};

    // The seven-bit GCD envelope alone needs 536 bytes of scratch. Together
    // with the three product envelopes this pays two capacity blocks before
    // the first multiplication's initialization block.
    let (result, evidence) =
        rational_binary(ArithmeticOperator::Add, (3, 4), (1, 6), wide_domain(), 2);
    let CallFailure::Accounting(stop) = result.expect_err("a compute block needs more work") else {
        panic!("expected typed accounting stop");
    };
    let AccountingStop::Denied(denial) = *stop else {
        panic!("expected work denial");
    };
    assert_eq!(denial.denied.counter, Counter::Work);
    assert_eq!(
        (
            denial.denied.limit,
            denial.denied.consumed,
            denial.denied.next
        ),
        (2, 2, 1)
    );
    assert_eq!(
        denial.event.kind,
        EventKind::BulkCompute(BulkPhase::MultiplyInitialization)
    );
    assert_eq!(denial.event.phase_block, Some(0));
    assert_eq!(denial.event, evidence.pending);
    assert_eq!(denial.paid, evidence.paid);
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn rational_negation_charges_the_unary_schedule() {
    // -(3/4): operands maxparts 3, one occurrence; arithmetic max(bits(3), bits(4)) = 3;
    // normalize 3/4 unreduced: 3.
    let mut body = Body::new();
    let operand = rational_literal(&mut body, rat(3, 4), wide_domain());
    rational_negate(&mut body, operand, wide_domain());
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        rational_result(&result.expect("the negation evaluates")),
        Some(rat(-3, 4))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 3);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn integer_division_into_a_rational_takes_each_operand_over_one() {
    // 6 / 4 = 3/2. Operands 6/1 and 4/1: maxparts 3 and 3.
    // N = bits(6)+bits(1) = 4, D = bits(1)+bits(4) = 4, so 4; unreduced 6/4: 3.
    let mut body = Body::new();
    let six = body.int(6);
    let four = body.int(4);
    divide(&mut body, six, four, wide_domain());
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        rational_result(&result.expect("the division evaluates")),
        Some(rat(3, 2))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 4);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn integer_division_by_zero_into_a_rational_is_undefined() {
    let mut body = Body::new();
    let six = body.int(6);
    let zero = body.int(0);
    divide(&mut body, six, zero, wide_domain());
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the division stops with an outcome");
    assert_eq!(undefined(&evaluation), Some(Undefined::DivisionByZero));
    // maxparts(6/1) = 3, maxparts(0/1) = 1.
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_rational_comparison_still_belongs_to_the_integer_family() {
    // The order node over rationals is evaluated by S1; S3 only feeds it.
    let mut body = Body::new();
    let l = rational_literal(&mut body, rat(1, 2), wide_domain());
    let r = rational_literal(&mut body, rat(2, 3), wide_domain());
    body.add(
        filament_checked::NodeKind::Order(
            filament_exact::OrderingOperator::Less,
            filament_checked::node::OrderedKind::Rationals,
            l,
            r,
        ),
        filament_exact::ValueType::Boolean,
    );
    let (result, _) = run(body, 1_000);
    assert_eq!(
        bool_result(&result.expect("the order evaluates")),
        Some(true)
    );
}

// ---- decimal ----------------------------------------------------------------

use filament_exact::{DecimalType, RoundingMode};
use filament_semantic_value::loss::ValueLoss;
use numeric::{
    convert_decimal, dec, decimal_literal, decimal_negate, decimal_op, decimal_result, decimal_type,
};

fn scale_two(mode: RoundingMode) -> DecimalType {
    decimal_type(-1000, 1000, 2, 2, mode)
}

#[test]
#[trace("FR-015-AC-9")]
fn decimal_addition_aligns_to_the_larger_scale_and_retains_the_result() {
    // 1.25 + 0.5 = (125, 2) + (5, 1) into scale 2: (175, 2).
    // operands: max(bits(125) = 7, bits(5) = 3) = 7, max(digits) = 3, two operands.
    // scale-expansion: (5, 1) shifts by 1: scale_expansion 1,
    //   sbits(5, 1) = bits(5) + bits(10) = 3 + 4 = 7, sdigits(5, 1) = 1 + 1 = 2.
    // arithmetic (+): A = (7, 7), G = (3, 2): integer_bits max(7, 7) + 1 = 8, digits max(3, 2) + 1 = 4.
    // no rounding step. retain: c = 175 at T = 2, k = 0: bits(175) = 8, digits 3, one occurrence.
    let target = scale_two(RoundingMode::Exact);
    let mut body = Body::new();
    let l = decimal_literal(&mut body, dec(125, 2), target.clone());
    let r = decimal_literal(&mut body, dec(5, 1), target.clone());
    decimal_op(&mut body, ArithmeticOperator::Add, l, r, target);
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the sum evaluates");
    assert_eq!(decimal_result(&evaluation), Some((big(175), 2)));
    assert!(evaluation.losses.is_empty());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_rounded_decimal_division_charges_rounding_and_records_its_loss() {
    // 1 / 3 into Decimal[..; 2, 2; nearest-even]: (33, 2) with a loss record.
    // operands (1, 0) and (3, 0): integer_bits max(1, 2) = 2, digits 1, two operands.
    // scale-expansion: the dividend shifts by T = 2: sbits(1, 2) = 1 + bits(100) = 8,
    //   sdigits(1, 2) = 1 + 2 = 3.
    // arithmetic (/): A = (8, 2), G = (3, 1): integer_bits 8, digits 3.
    // rounding: the same operand-derived sizes, 8 and 3.
    // retain: c = 33 at T, k = 0: bits(33) = 6, digits 2, one occurrence.
    let target = scale_two(RoundingMode::NearestEven);
    let mut body = Body::new();
    let one = decimal_literal(&mut body, dec(1, 0), target.clone());
    let three = decimal_literal(&mut body, dec(3, 0), target.clone());
    decimal_op(&mut body, ArithmeticOperator::Divide, one, three, target);
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the quotient evaluates");
    assert_eq!(decimal_result(&evaluation), Some((big(33), 2)));
    assert_eq!(evaluation.losses.len(), 1);
    let ValueLoss::Decimal(loss) = &evaluation.losses[0].loss else {
        panic!("a rounded decimal records a decimal loss");
    };
    assert_eq!(loss.rounded_coefficient(), &big(33));
    assert_eq!(loss.rounded_scale(), 2);
    assert_eq!(loss.mode(), RoundingMode::NearestEven);
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_strict_exact_decimal_division_that_must_round_is_refused() {
    let target = scale_two(RoundingMode::Exact);
    let mut body = Body::new();
    let one = decimal_literal(&mut body, dec(1, 0), target.clone());
    let three = decimal_literal(&mut body, dec(3, 0), target.clone());
    decimal_op(&mut body, ArithmeticOperator::Divide, one, three, target);
    let (result, _) = run(body, 1_000);
    assert!(matches!(
        result.expect("the quotient stops with an outcome").outcome,
        FamilyOutcome::Evaluated(Outcome::Refused(Refusal::InexactDecimal { .. }))
    ));
}

#[test]
#[trace("FR-015-AC-9")]
fn decimal_negation_keeps_the_value_at_the_target_scale() {
    // -(1.25) into scale 3: (-1250, 3).
    let target = decimal_type(-10_000, 10_000, 3, 3, RoundingMode::Exact);
    let mut body = Body::new();
    let operand = decimal_literal(&mut body, dec(125, 2), target.clone());
    decimal_negate(&mut body, operand, target);
    let (result, _) = run(body, 1_000);
    assert_eq!(
        decimal_result(&result.expect("the negation evaluates")),
        Some((big(-1250), 3))
    );
}

#[test]
#[trace("FR-015-AC-9")]
fn an_integer_converts_to_a_decimal_at_the_target_minimum_scale() {
    // convert<Decimal[-1000, 1000; 2, 2]>(7): (700, 2).
    // operands: bits(7) = 3, digits 1, one occurrence.
    // scale-expansion and arithmetic: scale_expansion 2, sbits(7, 2) = 3 + bits(100) = 10,
    //   sdigits(7, 2) = 1 + 2 = 3; retain carries the same sizes and one occurrence.
    let target = scale_two(RoundingMode::Exact);
    let mut body = Body::new();
    let seven = body.int(7);
    convert_decimal(&mut body, seven, target);
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        decimal_result(&result.expect("the conversion evaluates")),
        Some((big(700), 2))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn an_integer_outside_the_decimal_target_is_refused_before_the_retain() {
    // 7 into Decimal[-5, 5; 2, 2]: the coefficient 700 exceeds 5.
    let target = decimal_type(-5, 5, 2, 2, RoundingMode::Exact);
    let mut body = Body::new();
    let seven = body.int(7);
    convert_decimal(&mut body, seven, target);
    let (result, evidence) = run(body, 1_000);
    assert!(matches!(
        result
            .expect("the conversion stops with an outcome")
            .outcome,
        FamilyOutcome::Evaluated(Outcome::Refused(Refusal::DecimalOutOfDomain { .. }))
    ));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_rational_with_a_wide_denominator_converts_by_decimal_division() {
    // convert<Decimal[..; 2, 2; nearest-even]>(1/3), the source typed Rational[..; 1, 10]:
    // decimal division of (1, 0) by (3, 0), the same schedule as the division above.
    let target = scale_two(RoundingMode::NearestEven);
    let mut body = Body::new();
    let third = rational_literal(&mut body, rat(1, 3), domain(-10, 10, 1, 10));
    convert_decimal(&mut body, third, target);
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the conversion evaluates");
    assert_eq!(decimal_result(&evaluation), Some((big(33), 2)));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_decimal_converts_to_a_narrower_scale_with_a_loss_record() {
    // convert<Decimal[..; 1, 1; nearest-even]>(1.25): the tie rounds to even, (12, 1).
    let source = scale_two(RoundingMode::Exact);
    let target = decimal_type(-1000, 1000, 1, 1, RoundingMode::NearestEven);
    let mut body = Body::new();
    let operand = decimal_literal(&mut body, dec(125, 2), source);
    convert_decimal(&mut body, operand, target);
    let (result, _) = run(body, 1_000);
    let evaluation = result.expect("the conversion evaluates");
    assert_eq!(decimal_result(&evaluation), Some((big(12), 1)));
    assert_eq!(evaluation.losses.len(), 1);
}

// ---- IEEE -------------------------------------------------------------------

use filament_exact::{IeeeFlag, IeeeValue};
use numeric::{
    f32_literal, f64_literal, float_result, ieee_bit_identical, ieee_equal, ieee_op, ieee_sqrt,
    ieee_total_order,
};

fn f64_value(result: &filament_eval::Evaluation) -> Option<f64> {
    float_result(result).map(|value| f64::from_bits(value.bits()))
}

#[test]
#[trace("FR-015-AC-9")]
fn finite_ieee_arithmetic_retains_one_result_at_the_width() {
    // 1.5 + 2.25 = 3.75 exactly. The IEEE result admission records
    // binary64's width and two operands in the paid size counters.
    let mut body = Body::new();
    let l = f64_literal(&mut body, 1.5);
    let r = f64_literal(&mut body, 2.25);
    ieee_op(
        &mut body,
        ArithmeticOperator::Add,
        RoundingMode::Exact,
        l,
        r,
    );
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the sum evaluates");
    assert_eq!(f64_value(&evaluation), Some(3.75));
    assert!(evaluation.losses.is_empty());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn an_exceptional_ieee_operation_retains_one_result() {
    // NaN + 1.0 is decided by the NaN operand without rounding.
    let mut body = Body::new();
    let l = f64_literal(&mut body, f64::NAN);
    let r = f64_literal(&mut body, 1.0);
    ieee_op(
        &mut body,
        ArithmeticOperator::Add,
        RoundingMode::Exact,
        l,
        r,
    );
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the sum evaluates");
    assert!(f64_value(&evaluation).is_some_and(f64::is_nan));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn ieee_division_by_zero_is_infinity_with_a_flag_loss_and_one_result() {
    let mut body = Body::new();
    let l = f64_literal(&mut body, 1.0);
    let r = f64_literal(&mut body, 0.0);
    ieee_op(
        &mut body,
        ArithmeticOperator::Divide,
        RoundingMode::Exact,
        l,
        r,
    );
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the quotient evaluates");
    assert_eq!(f64_value(&evaluation), Some(f64::INFINITY));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
    assert_eq!(evaluation.losses.len(), 1);
    let ValueLoss::IeeeFlags(flags) = &evaluation.losses[0].loss else {
        panic!("a raised flag is recorded as an IEEE flags loss");
    };
    assert!(flags.contains(IeeeFlag::DivideByZero));
}

#[test]
#[trace("FR-015-AC-9")]
fn strict_exact_square_root_of_two_is_refused_without_retention() {
    let mut body = Body::new();
    let two = f64_literal(&mut body, 2.0);
    ieee_sqrt(&mut body, RoundingMode::Exact, two);
    let (result, evidence) = run(body, 1_000);
    assert!(matches!(
        result.expect("the root stops with an outcome").outcome,
        FamilyOutcome::Evaluated(Outcome::Refused(_))
    ));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn nearest_even_square_root_rounds_once_and_raises_inexact() {
    let mut body = Body::new();
    let two = f64_literal(&mut body, 2.0);
    ieee_sqrt(&mut body, RoundingMode::NearestEven, two);
    let (result, _) = run(body, 1_000);
    let evaluation = result.expect("the root evaluates");
    // The correctly rounded binary64 square root of two.
    assert_eq!(
        float_result(&evaluation),
        Some(IeeeValue::binary64(0x3FF6_A09E_667F_3BCD))
    );
    assert_eq!(evaluation.losses.len(), 1);
    let ValueLoss::IeeeFlags(flags) = &evaluation.losses[0].loss else {
        panic!("a raised flag is recorded as an IEEE flags loss");
    };
    assert!(flags.contains(IeeeFlag::Inexact));
}

#[test]
#[trace("FR-015-AC-9")]
fn fused_multiply_add_charges_arity_three_at_each_width() {
    // 2 * 3 + 1 = 7 exactly.
    let mut body = Body::new();
    let a = f64_literal(&mut body, 2.0);
    let b = f64_literal(&mut body, 3.0);
    let c = f64_literal(&mut body, 1.0);
    body.add(
        filament_checked::NodeKind::IeeeFloat64Fma(RoundingMode::Exact, a, b, c),
        numeric::f64_type(),
    );
    let (result, evidence) = run(body, 1_000);
    assert_eq!(f64_value(&result.expect("the fma evaluates")), Some(7.0));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 3);

    let mut body = Body::new();
    let a = f32_literal(&mut body, 2.0);
    let b = f32_literal(&mut body, 3.0);
    let c = f32_literal(&mut body, 1.0);
    body.add(
        filament_checked::NodeKind::IeeeFloat32Fma(RoundingMode::Exact, a, b, c),
        numeric::f32_type(),
    );
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the fma evaluates");
    assert_eq!(
        float_result(&evaluation),
        Some(IeeeValue::binary32(7.0_f32.to_bits()))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 32);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 3);
}

#[test]
#[trace("FR-015-AC-9")]
fn ieee_comparisons_charge_operands_and_retain_and_decide_by_their_own_rule() {
    // numericEqual: +0 equals -0, NaN equals nothing.
    // totalOrder(a, b) is a <= b in the total order: -0 < +0.
    // bitIdentical compares bit patterns: +0 and -0 differ.
    let pair = |build: fn(
        &mut Body,
        filament_checked::node::NodeId,
        filament_checked::node::NodeId,
    ) -> filament_checked::node::NodeId,
                left: f64,
                right: f64| {
        let mut body = Body::new();
        let l = f64_literal(&mut body, left);
        let r = f64_literal(&mut body, right);
        build(&mut body, l, r);
        let (result, evidence) = run(body, 1_000);
        (
            bool_result(&result.expect("the comparison evaluates")),
            evidence,
        )
    };
    let (value, charges) = pair(ieee_equal, 0.0, -0.0);
    assert_eq!(value, Some(true));
    assert_eq!(charges.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(charges.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(charges.consumed(LimitKind::ValueOccurrences), 2);
    assert_eq!(pair(ieee_equal, f64::NAN, f64::NAN).0, Some(false));
    assert_eq!(pair(ieee_total_order, -0.0, 0.0).0, Some(true));
    assert_eq!(pair(ieee_total_order, 0.0, -0.0).0, Some(false));
    let (value, charges) = pair(ieee_bit_identical, 0.0, -0.0);
    assert_eq!(value, Some(false));
    assert_eq!(charges.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(charges.consumed(LimitKind::IntegerBits), 64);
    assert_eq!(charges.consumed(LimitKind::ValueOccurrences), 2);
    assert_eq!(pair(ieee_bit_identical, 1.5, 1.5).0, Some(true));
}

#[test]
#[trace("FR-015-AC-9")]
fn an_ieee_value_converts_to_an_exact_rational_with_signed_zero_loss() {
    use numeric::ieee_to_rational;
    // 0.75 = 3/4: operands width 64 and one occurrence, exact-intermediate maxparts(3/4) = 3.
    let mut body = Body::new();
    let operand = f64_literal(&mut body, 0.75);
    ieee_to_rational(&mut body, operand, wide_domain());
    let (result, evidence) = run(body, 1_000);
    let evaluation = result.expect("the conversion evaluates");
    assert_eq!(rational_result(&evaluation), Some(rat(3, 4)));
    assert!(evaluation.losses.is_empty());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);

    // -0.0 converts to 0 and records the lost sign.
    let mut body = Body::new();
    let operand = f64_literal(&mut body, -0.0);
    ieee_to_rational(&mut body, operand, wide_domain());
    let (result, _) = run(body, 1_000);
    let evaluation = result.expect("the conversion evaluates");
    assert_eq!(rational_result(&evaluation), Some(rat(0, 1)));
    assert_eq!(evaluation.losses.len(), 1);
    assert!(matches!(evaluation.losses[0].loss, ValueLoss::IeeeExact(_)));

    // An infinity has no exact value: undefined after ieee.operands.
    let mut body = Body::new();
    let operand = f64_literal(&mut body, f64::INFINITY);
    ieee_to_rational(&mut body, operand, wide_domain());
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        undefined(&result.expect("the conversion stops")),
        Some(Undefined::IeeeNotFinite)
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
}

// ---- quantities -------------------------------------------------------------

use filament_checked::NodeKind;
use numeric::{millisecond, quantity_literal, quantity_node, quantity_result, second, unit_types};

fn run_units(
    body: Body,
) -> (
    Result<filament_eval::Evaluation, filament_eval::CallFailure>,
    term::AccountingEvidence,
) {
    evaluate(
        &Package::with_types(Vec::new(), unit_types()),
        expression(Vec::new(), body.finish()),
        Vec::new(),
        1_000,
    )
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_addition_in_one_unit_retains_the_sum() {
    // 3 ms + 4 ms = 7 ms, no edge.
    // read 1: one operand read, maxparts(3/1) = max(bits(3), bits(1)) = 2.
    // read 2: two operands read, max(2, maxparts(4/1) = 3) = 3.
    // rational event: N = max(bits(3)+bits(1), bits(4)+bits(1)) + 1 = 5, D = 1 + 1 = 2, so 5.
    // target-domain: an unbounded rational charges no size. retain: one occurrence.
    let mut body = Body::new();
    let l = quantity_literal(&mut body, 3, 1, millisecond());
    let r = quantity_literal(&mut body, 4, 1, millisecond());
    quantity_node(
        &mut body,
        NodeKind::Quantity(ArithmeticOperator::Add, l, r),
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the sum evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(7, 1));
    assert_eq!(quantity.unit(), &millisecond());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
    assert_eq!(evidence.consumed(LimitKind::IntegerBits), 5);
    assert_eq!(evidence.consumed(LimitKind::ValueOccurrences), 2);
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_negation_keeps_the_unit_and_retains_the_result() {
    // -(3 ms): read maxparts 2; the unary event max(bits(3), bits(1)) = 2.
    let mut body = Body::new();
    let operand = quantity_literal(&mut body, 3, 1, millisecond());
    quantity_node(&mut body, NodeKind::QuantityNegate(operand), millisecond());
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the negation evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(-3, 1));
    assert_eq!(quantity.unit(), &millisecond());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_multiplication_accounts_for_both_root_paths() {
    // 3 ms * 2 ms: each side is one edge from ms to s, charged as unit_edges 1 then 2,
    // all before any rational event. Each edge has two events (scale, then offset);
    // the operation's own event follows: five rational events in all.
    // The values at the root are 3/1000 and 1/500; the product is 3/500000.
    let mut body = Body::new();
    let l = quantity_literal(&mut body, 3, 1, millisecond());
    let r = quantity_literal(&mut body, 2, 1, millisecond());
    quantity_node(
        &mut body,
        NodeKind::Quantity(ArithmeticOperator::Multiply, l, r),
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the product evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(3, 500_000));
    assert_eq!(evidence.consumed(LimitKind::UnitEdges), 2);
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_division_by_a_zero_quantity_is_undefined_before_any_edge() {
    let mut body = Body::new();
    let l = quantity_literal(&mut body, 3, 1, millisecond());
    let r = quantity_literal(&mut body, 0, 1, millisecond());
    quantity_node(
        &mut body,
        NodeKind::Quantity(ArithmeticOperator::Divide, l, r),
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    assert_eq!(
        undefined(&result.expect("the quotient stops")),
        Some(Undefined::DivisionByZero)
    );
    // Two identity reads, then the zero divisor, with no edge charged.
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_integer_power_converts_to_the_root_and_raises_the_exact_value() {
    // (3 ms)^2: one edge (unit_edges 1), the edge's two events, then the power event
    // max(1, |2| * maxparts(3/1000)) = 2 * max(bits(3), bits(1000)) = 2 * 10 = 20.
    // Value (3/1000)^2 = 9/1000000.
    let mut body = Body::new();
    let base = quantity_literal(&mut body, 3, 1, millisecond());
    let exponent = body.int(2);
    quantity_node(
        &mut body,
        NodeKind::QuantityPower(base, exponent),
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the power evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(9, 1_000_000));
    assert_eq!(evidence.consumed(LimitKind::UnitEdges), 1);
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn quantity_scaling_keeps_the_unit_and_retains_the_result() {
    // 3 ms * 2 = 6 ms. read maxparts(3/1) = 2; event N = bits(3)+bits(1) = 3... for `*`:
    // N = bits(a)+bits(c) = 2 + 2 = 4, D = bits(b)+bits(d) = 1 + 1 = 2, so 4. No edge and no
    // target-domain (FR-142 "Quantity scaling").
    let mut body = Body::new();
    let q = quantity_literal(&mut body, 3, 1, millisecond());
    let factor = body.int(2);
    quantity_node(
        &mut body,
        NodeKind::QuantityScale {
            quantity: q,
            factor,
        },
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the scaling evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(6, 1));
    assert_eq!(quantity.unit(), &millisecond());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);

    // 3 ms / 2 = 3/2 ms: for `/`, N = bits(a)+bits(d) = 2 + 1 = 3, D = bits(b)+bits(c) = 1 + 2 = 3.
    let mut body = Body::new();
    let q = quantity_literal(&mut body, 3, 1, millisecond());
    let factor = body.int(2);
    quantity_node(
        &mut body,
        NodeKind::QuantityScaleDiv {
            quantity: q,
            factor,
        },
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the scaling evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(3, 2));
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_rational_factor_scales_a_quantity_and_a_zero_divisor_is_undefined_after_the_read() {
    // 3 ms * (1/4) = 3/4 ms.
    let mut body = Body::new();
    let q = quantity_literal(&mut body, 3, 1, millisecond());
    let factor = rational_literal(&mut body, rat(1, 4), wide_domain());
    quantity_node(
        &mut body,
        NodeKind::QuantityScale {
            quantity: q,
            factor,
        },
        millisecond(),
    );
    let (result, _) = run_units(body);
    let quantity = quantity_result(&result.expect("the scaling evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(3, 4));

    // 3 ms / 0 is undefined after the identity read and before the arithmetic charge.
    let mut body = Body::new();
    let q = quantity_literal(&mut body, 3, 1, millisecond());
    let zero = body.int(0);
    quantity_node(
        &mut body,
        NodeKind::QuantityScaleDiv {
            quantity: q,
            factor: zero,
        },
        millisecond(),
    );
    let (result, evidence) = run_units(body);
    assert_eq!(
        undefined(&result.expect("the scaling stops")),
        Some(Undefined::DivisionByZero)
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
    let _ = second();
}

// ---- scalar conversion --------------------------------------------------------

use filament_exact::ValueType;
use numeric::convert_scalar;

#[test]
#[trace("FR-015-AC-9")]
fn integral_rational_conversions_need_no_result_retention() {
    let mut body = Body::new();
    let five = body.int(5);
    convert_scalar(
        &mut body,
        five,
        ValueType::Integer,
        ValueType::Rational(wide_domain()),
    );
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        rational_result(&result.expect("the conversion evaluates")),
        Some(rat(5, 1))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);

    let mut body = Body::new();
    let seven = rational_literal(&mut body, rat(7, 1), domain(-100, 100, 1, 1));
    convert_scalar(
        &mut body,
        seven,
        ValueType::Rational(domain(-100, 100, 1, 1)),
        ValueType::Integer,
    );
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        numeric::int_result(&result.expect("the conversion evaluates")),
        Some(big(7))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 0);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_decimal_converts_to_a_rational_by_the_decimal_to_exact_schedule() {
    // 1.25 = (125, 2) -> 5/4.
    // operands: bits(125) = 7, digits 3, one occurrence.
    // scale-expansion: scale_expansion 2, bits(10^2 = 100) = 7.
    // arithmetic: integer_bits max(7, 7) = 7, decimal_digits max(3, 2 + 1) = 3.
    // retain: maxparts(5/4) = max(bits(5), bits(4)) = 3, one occurrence.
    let source = scale_two(RoundingMode::Exact);
    let mut body = Body::new();
    let operand = decimal_literal(&mut body, dec(125, 2), source.clone());
    convert_scalar(
        &mut body,
        operand,
        ValueType::Decimal(source),
        ValueType::Rational(wide_domain()),
    );
    let (result, evidence) = run(body, 1_000);
    assert_eq!(
        rational_result(&result.expect("the conversion evaluates")),
        Some(rat(5, 4))
    );
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

#[test]
#[trace("FR-015-AC-9")]
fn a_quantity_converts_between_units_along_its_root_paths() {
    // 3 s -> ms: the source is the root (no edge); the target ms is one edge from the root,
    // walked in reverse: subtract the offset 0, then divide by the scale 1/1000.
    // read: maxparts(3/1) = 2, one operand. edge: unit_edges 1.
    // subtract: N = max(bits(3)+bits(1), bits(0)+bits(1)) + 1 = 4, D = 2, so 4.
    // divide 3/1 by 1/1000: N = bits(3)+bits(1000) = 2 + 10 = 12, D = 1 + 1 = 2, so 12.
    // exact target: target-domain carries no size; retain one occurrence. 3 s = 3000 ms.
    let mut body = Body::new();
    let operand = quantity_literal(&mut body, 3, 1, second());
    convert_scalar(
        &mut body,
        operand,
        ValueType::Quantity(second()),
        ValueType::Quantity(millisecond()),
    );
    let (result, evidence) = run_units(body);
    let quantity = quantity_result(&result.expect("the conversion evaluates")).expect("a quantity");
    assert_eq!(quantity.magnitude(), &rat(3000, 1));
    assert_eq!(quantity.unit(), &millisecond());
    assert_eq!(evidence.consumed(LimitKind::ResultUnits), 1);
}

// ---- every numeric kind -------------------------------------------------------

use ix_trace_rs::trace;

/// One numeric node kind with its builder, value predicate and result-retention allowance.
struct KindCase {
    kind: &'static str,
    build: fn(&mut Body),
    value: fn(&filament_eval::Evaluation) -> bool,
    retained: u64,
}

fn quantity_is(
    evaluation: &filament_eval::Evaluation,
    n: i64,
    d: i64,
    unit: filament_exact::UnitId,
) -> bool {
    quantity_result(evaluation).is_some_and(|q| q.magnitude() == &rat(n, d) && q.unit() == &unit)
}

fn two_floats(
    body: &mut Body,
    a: f64,
    b: f64,
) -> (
    filament_checked::node::NodeId,
    filament_checked::node::NodeId,
) {
    (f64_literal(body, a), f64_literal(body, b))
}

fn kind_cases() -> Vec<KindCase> {
    vec![
        KindCase {
            kind: "divide",
            build: |body| {
                let (six, four) = (body.int(6), body.int(4));
                divide(body, six, four, wide_domain());
            },
            value: |e| rational_result(e) == Some(rat(3, 2)),
            retained: 1,
        },
        KindCase {
            kind: "rational",
            build: |body| {
                let l = rational_literal(body, rat(3, 4), wide_domain());
                let r = rational_literal(body, rat(1, 6), wide_domain());
                rational_op(body, ArithmeticOperator::Add, l, r, wide_domain());
            },
            value: |e| rational_result(e) == Some(rat(11, 12)),
            retained: 1,
        },
        KindCase {
            kind: "rational_negate",
            build: |body| {
                let operand = rational_literal(body, rat(3, 4), wide_domain());
                rational_negate(body, operand, wide_domain());
            },
            value: |e| rational_result(e) == Some(rat(-3, 4)),
            retained: 1,
        },
        KindCase {
            kind: "decimal",
            build: |body| {
                let target = scale_two(RoundingMode::Exact);
                let l = decimal_literal(body, dec(125, 2), target.clone());
                let r = decimal_literal(body, dec(5, 1), target.clone());
                decimal_op(body, ArithmeticOperator::Add, l, r, target);
            },
            value: |e| decimal_result(e) == Some((big(175), 2)),
            retained: 1,
        },
        KindCase {
            // -(1.25) into scale 3. operands: bits(125) = 7, digits 3, one operand.
            // scale-expansion: negation aligns no operand, so no coefficient is expanded: scale_expansion 0 and no size amount.
            // arithmetic (negation): bits(c) = 7, digits(c) = 3.
            // retain: c = -125 at s = 2, k = 3 - 2 = 1: scale_expansion 1, sbits(125, 1) = 11,
            // sdigits 4, one occurrence.
            kind: "decimal_negate",
            build: |body| {
                let target = decimal_type(-10_000, 10_000, 3, 3, RoundingMode::Exact);
                let operand = decimal_literal(body, dec(125, 2), target.clone());
                decimal_negate(body, operand, target);
            },
            value: |e| decimal_result(e) == Some((big(-1250), 3)),
            retained: 1,
        },
        KindCase {
            kind: "convert_decimal",
            build: |body| {
                let seven = body.int(7);
                convert_decimal(body, seven, scale_two(RoundingMode::Exact));
            },
            value: |e| decimal_result(e) == Some((big(700), 2)),
            retained: 1,
        },
        KindCase {
            kind: "ieee",
            build: |body| {
                let (l, r) = two_floats(body, 1.5, 2.25);
                ieee_op(body, ArithmeticOperator::Add, RoundingMode::Exact, l, r);
            },
            value: |e| f64_value(e) == Some(3.75),
            retained: 1,
        },
        KindCase {
            kind: "ieee_square_root",
            build: |body| {
                let four = f64_literal(body, 4.0);
                ieee_sqrt(body, RoundingMode::Exact, four);
            },
            value: |e| f64_value(e) == Some(2.0),
            retained: 1,
        },
        KindCase {
            kind: "ieee_fma (binary64)",
            build: |body| {
                let (a, b, c) = (
                    f64_literal(body, 2.0),
                    f64_literal(body, 3.0),
                    f64_literal(body, 1.0),
                );
                body.add(
                    filament_checked::NodeKind::IeeeFloat64Fma(RoundingMode::Exact, a, b, c),
                    numeric::f64_type(),
                );
            },
            value: |e| f64_value(e) == Some(7.0),
            retained: 1,
        },
        KindCase {
            kind: "ieee_fma (binary32)",
            build: |body| {
                let (a, b, c) = (
                    f32_literal(body, 2.0),
                    f32_literal(body, 3.0),
                    f32_literal(body, 1.0),
                );
                body.add(
                    filament_checked::NodeKind::IeeeFloat32Fma(RoundingMode::Exact, a, b, c),
                    numeric::f32_type(),
                );
            },
            value: |e| float_result(e) == Some(IeeeValue::binary32(7.0_f32.to_bits())),
            retained: 1,
        },
        KindCase {
            kind: "ieee_numeric_equality",
            build: |body| {
                let (l, r) = two_floats(body, 0.0, -0.0);
                ieee_equal(body, l, r);
            },
            value: |e| bool_result(e) == Some(true),
            retained: 1,
        },
        KindCase {
            kind: "ieee_total_order",
            build: |body| {
                let (l, r) = two_floats(body, -0.0, 0.0);
                ieee_total_order(body, l, r);
            },
            value: |e| bool_result(e) == Some(true),
            retained: 1,
        },
        KindCase {
            kind: "ieee_bit_identical",
            build: |body| {
                let (l, r) = two_floats(body, 0.0, -0.0);
                ieee_bit_identical(body, l, r);
            },
            value: |e| bool_result(e) == Some(false),
            retained: 1,
        },
        KindCase {
            kind: "ieee_to_rational",
            build: |body| {
                let operand = f64_literal(body, 0.75);
                numeric::ieee_to_rational(body, operand, wide_domain());
            },
            value: |e| rational_result(e) == Some(rat(3, 4)),
            retained: 1,
        },
        KindCase {
            kind: "quantity",
            build: |body| {
                let l = quantity_literal(body, 3, 1, millisecond());
                let r = quantity_literal(body, 4, 1, millisecond());
                quantity_node(
                    body,
                    NodeKind::Quantity(ArithmeticOperator::Add, l, r),
                    millisecond(),
                );
            },
            value: |e| quantity_is(e, 7, 1, millisecond()),
            retained: 1,
        },
        KindCase {
            kind: "quantity_scale",
            build: |body| {
                let q = quantity_literal(body, 3, 1, millisecond());
                let factor = body.int(2);
                quantity_node(
                    body,
                    NodeKind::QuantityScale {
                        quantity: q,
                        factor,
                    },
                    millisecond(),
                );
            },
            value: |e| quantity_is(e, 6, 1, millisecond()),
            retained: 1,
        },
        KindCase {
            kind: "quantity_scale_div",
            build: |body| {
                let q = quantity_literal(body, 3, 1, millisecond());
                let factor = body.int(2);
                quantity_node(
                    body,
                    NodeKind::QuantityScaleDiv {
                        quantity: q,
                        factor,
                    },
                    millisecond(),
                );
            },
            value: |e| quantity_is(e, 3, 2, millisecond()),
            retained: 1,
        },
        KindCase {
            kind: "quantity_negate",
            build: |body| {
                let operand = quantity_literal(body, 3, 1, millisecond());
                quantity_node(body, NodeKind::QuantityNegate(operand), millisecond());
            },
            value: |e| quantity_is(e, -3, 1, millisecond()),
            retained: 1,
        },
        KindCase {
            // (3 ms)^2: read maxparts(3/1) = 2; one edge; the edge's scale event
            // 3/1 * 1/1000 has N = 2 + 1 = 3, D = 1 + 10 = 11, so 11; its offset event
            // 3/1000 + 0/1 has N = max(2 + 1, 1 + 10) + 1 = 12, D = 10 + 1 = 11, so 12;
            // the power event max(1, 2 * maxparts(3/1000) = 2 * 10) = 20.
            kind: "quantity_power",
            build: |body| {
                let base = quantity_literal(body, 3, 1, millisecond());
                let exponent = body.int(2);
                quantity_node(body, NodeKind::QuantityPower(base, exponent), millisecond());
            },
            value: |e| quantity_result(e).is_some_and(|q| q.magnitude() == &rat(9, 1_000_000)),
            retained: 1,
        },
        KindCase {
            kind: "convert_scalar",
            build: |body| {
                let source = scale_two(RoundingMode::Exact);
                let operand = decimal_literal(body, dec(125, 2), source.clone());
                convert_scalar(
                    body,
                    operand,
                    ValueType::Decimal(source),
                    ValueType::Rational(wide_domain()),
                );
            },
            value: |e| rational_result(e) == Some(rat(5, 4)),
            retained: 1,
        },
    ]
}

#[test]
#[trace("FR-015-AC-9")]
fn every_numeric_kind_completes_with_its_value_and_retention() {
    // Each kind must produce its checked value and retain exactly the result.
    for case in kind_cases() {
        let mut body = Body::new();
        (case.build)(&mut body);
        let (result, evidence) = run_units(body);
        let evaluation = result.unwrap_or_else(|_| panic!("{} evaluates", case.kind));
        assert!((case.value)(&evaluation), "{}: wrong value", case.kind);
        assert_eq!(
            evidence.consumed(LimitKind::ResultUnits),
            case.retained,
            "{}: result retention",
            case.kind
        );
    }
}
