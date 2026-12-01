//! The code checks a gate can run: pure, in-process profiles pinned by name
//! and exact version.

pub struct CodeCheck {
    pub id: &'static str,
    pub version: &'static str,
    /// What the check's one parameter, `check_value`, holds.
    pub parameter: &'static str,
}

pub const CODE_CHECKS: &[CodeCheck] = &[
    CodeCheck {
        id: "output_absent",
        version: "1",
        parameter: "Forbidden text",
    },
    CodeCheck {
        id: "output_contains",
        version: "1",
        parameter: "Required text",
    },
    CodeCheck {
        id: "exit_code",
        version: "1",
        parameter: "Exit code",
    },
];

/// Evaluate a gate against its routed input, and the run's ledger it came
/// from, without changing the ledger.
pub trait GateEvaluator: Send + Sync {
    fn evaluate(
        &self,
        gate: &ahjo_relay_model::Gate,
        input: &crate::RoutedInput,
        events: &[crate::RunEvent],
    ) -> Result<crate::JudgeVerdict, crate::Error>;
}

pub struct CodeGateEvaluator;
impl GateEvaluator for CodeGateEvaluator {
    fn evaluate(
        &self,
        gate: &ahjo_relay_model::Gate,
        input: &crate::RoutedInput,
        events: &[crate::RunEvent],
    ) -> Result<crate::JudgeVerdict, crate::Error> {
        evaluate_code_check(
            gate,
            &input.text,
            crate::command_step::recorded_exit_code(events, input),
        )
    }
}

/// The registered check with this exact name and version.
pub fn code_check(id: &str, version: &str) -> Option<&'static CodeCheck> {
    (CODE_CHECKS.iter()).find(|check| check.id == id.trim() && check.version == version.trim())
}

/// Every registered check as `name@version`, sorted.
pub fn code_check_names() -> Vec<String> {
    CODE_CHECKS
        .iter()
        .map(|check| format!("{}@{}", check.id, check.version))
        .collect()
}

/// Evaluate a registered profile against the exact routed text and, for
/// `exit_code`, the exit code its command step recorded.
pub fn evaluate_code_check(
    gate: &ahjo_relay_model::Gate,
    output: &str,
    exited: Option<i64>,
) -> Result<crate::JudgeVerdict, crate::Error> {
    let check = gate.check.trim();
    if code_check(check, &gate.check_version).is_none() || gate.check_value.trim().is_empty() {
        return Err(crate::Error::new(
            "invalid_code_check",
            format!("gate {:?} has an invalid code check", gate.id),
        ));
    }
    if output.len() > 256 * 1024 || output.len().saturating_mul(gate.check_value.len()) > 512 * 1024
    {
        return Err(crate::Error::new(
            "evaluator_budget_exceeded",
            format!("gate {:?} evaluator exhausted its input budget", gate.id),
        ));
    }
    if check == "exit_code" {
        return exit_code(gate, exited);
    }
    let contains = output.contains(&gate.check_value);
    let passed = if check == "output_contains" {
        contains
    } else {
        !contains
    };
    let detail = if contains && check == "output_absent" {
        "unexpectedly contains"
    } else if contains {
        "contains"
    } else {
        "does not contain"
    };
    let reason = format!("check {check}: output {detail} {:?}", gate.check_value);
    Ok(crate::JudgeVerdict {
        verdict: if passed { "pass" } else { "fail" }.into(),
        evidence: vec![reason.clone()],
        reason,
    })
}

/// Passes when the command step the input came from exited with the code
/// the gate names. Input from anything but a command that exited is refused
/// by validation, so it is an error rather than a fail.
fn exit_code(
    gate: &ahjo_relay_model::Gate,
    exited: Option<i64>,
) -> Result<crate::JudgeVerdict, crate::Error> {
    let invalid = |message: String| crate::Error::new("invalid_code_check", message);
    let expected: i64 = gate.check_value.trim().parse().map_err(|_| {
        invalid(format!(
            "gate {:?} checks exit code {:?}, which is no whole number",
            gate.id, gate.check_value
        ))
    })?;
    let exited = exited.ok_or_else(|| {
        invalid(format!(
            "gate {:?} checks an exit code, but its input came from no command step that exited",
            gate.id
        ))
    })?;
    let reason = if exited == expected {
        format!("check exit_code: the command exited with {exited}")
    } else {
        format!("check exit_code: the command exited with {exited}, not {expected}")
    };
    Ok(crate::JudgeVerdict {
        verdict: if exited == expected { "pass" } else { "fail" }.into(),
        evidence: vec![reason.clone()],
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::evaluate_code_check;
    use ahjo_relay_model::Gate;

    #[test]
    fn checks_the_exact_output_with_bounded_input() {
        let mut gate = Gate {
            id: "review".into(),
            check: "output_contains".into(),
            check_version: "1".into(),
            check_value: "PASS".into(),
            ..Default::default()
        };
        assert_eq!(
            evaluate_code_check(&gate, "PASS\n", None).unwrap().verdict,
            "pass"
        );
        assert_eq!(
            evaluate_code_check(&gate, "pass", None).unwrap().verdict,
            "fail"
        );
        gate.check = "output_absent".into();
        assert_eq!(
            evaluate_code_check(&gate, "PASS", None).unwrap().verdict,
            "fail"
        );
        assert_eq!(
            evaluate_code_check(&gate, "ok", None).unwrap().verdict,
            "pass"
        );
        assert!(evaluate_code_check(&gate, &"x".repeat(256 * 1024 + 1), None).is_err());
        gate.check_version = "2".into();
        assert!(evaluate_code_check(&gate, "ok", None).is_err());
    }

    #[test]
    fn exit_code_reads_the_exit_code_the_command_recorded() {
        let gate = Gate {
            id: "clean".into(),
            check: "exit_code".into(),
            check_version: "1".into(),
            check_value: "0".into(),
            ..Default::default()
        };
        // The text says nothing: what the command step recorded decides.
        let pass = evaluate_code_check(&gate, "exit code: 1", Some(0));
        assert_eq!(pass.unwrap().verdict, "pass");
        let fail = evaluate_code_check(&gate, "exit code: 0", Some(1)).unwrap();
        assert_eq!(fail.verdict, "fail");
        assert_eq!(
            fail.reason,
            "check exit_code: the command exited with 1, not 0"
        );
        // An agent's text that names an exit code is not a command's.
        let error = evaluate_code_check(&gate, "exit code: 0", None).unwrap_err();
        assert_eq!(error.code, "invalid_code_check");
    }
}
