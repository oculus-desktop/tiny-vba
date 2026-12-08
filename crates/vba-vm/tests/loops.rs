//! `Do … Loop`, `While … Wend`, `Select Case` and `Exit Do`.
use std::error::Error;
use vba_compiler::{CompileOptions, compile};
use vba_diagnostics::{SourceFile, SourceId};
use vba_values::Value;
use vba_vm::{self as vm, Limits, NoHost, Outcome, ReturnValue, Session};

type R<T = ()> = Result<T, Box<dyn Error>>;

fn run(body: &str) -> R<Value> {
    let text = format!("Function Answer() As Long\n{body}\nEnd Function\n");
    let file = SourceFile::new(SourceId(1), "test.bas".into(), text)?;
    let options = CompileOptions {
        capabilities: vm::capabilities(),
        ..Default::default()
    };
    let mut session = Session::new(compile(&file, &options)?, 100, vec![], None, Limits::default())?;
    for _ in 0..10_000 {
        match session.run_slice(&mut NoHost, 50, &mut |_| Ok(false))? {
            Outcome::Yielded => continue,
            Outcome::Completed(ReturnValue::Function(value)) => return Ok(value),
            other => return Err(format!("{other:?}").into()),
        }
    }
    Err("did not finish".into())
}

fn is(body: &str, expected: i32) -> R {
    assert_eq!(run(body)?, Value::Long(expected), "{body}");
    Ok(())
}

#[test]
fn every_do_form_tests_at_the_right_end() -> R {
    is("Dim i As Long\nDo While i < 5\ni = i + 1\nLoop\nAnswer = i", 5)?;
    is("Dim i As Long\nDo Until i >= 5\ni = i + 1\nLoop\nAnswer = i", 5)?;
    is("Dim i As Long\ni = 9\nDo While i < 5\ni = i + 1\nLoop\nAnswer = i", 9)?;
    is("Dim i As Long\ni = 9\nDo\ni = i + 1\nLoop While i < 5\nAnswer = i", 10)?;
    is("Dim i As Long\nDo\ni = i + 1\nLoop Until i = 3\nAnswer = i", 3)?;
    is("Dim i As Long\nWhile i < 4\ni = i + 1\nWend\nAnswer = i", 4)?;
    is("Dim i As Long\nDo While i < 3: i = i + 1: Loop\nAnswer = i", 3)
}

#[test]
fn exit_do_leaves_the_nearest_do_only() -> R {
    is(
        "Dim i As Long, j As Long, n As Long\nDo While i < 3\ni = i + 1\nj = 0\nDo\nj = j + 1\nIf j = 2 Then Exit Do\nn = n + 1\nLoop\nLoop\nAnswer = n * 10 + i",
        33,
    )?;
    is(
        "Dim i As Long, n As Long\nDo\nFor i = 1 To 10\nIf i = 4 Then Exit Do\nn = n + i\nNext\nLoop\nAnswer = n",
        6,
    )?;
    is(
        "Dim i As Long, n As Long\nFor i = 1 To 3\nDo\nExit For\nLoop\nNext\nAnswer = i",
        1,
    )?;
    is(
        "Dim i As Long\nDo\nWhile i < 100\ni = i + 1\nIf i = 7 Then Exit Do\nWend\nLoop\nAnswer = i",
        7,
    )
}

#[test]
fn leaving_a_for_each_with_exit_do_frees_its_control() -> R {
    is(
        "Dim a(1 To 3) As Long, v As Variant, n As Long, k As Long\na(1) = 1\na(2) = 2\na(3) = 3\nFor k = 1 To 3\nDo\nFor Each v In a\nn = n + v\nExit Do\nNext\nLoop\nNext\nAnswer = n",
        3,
    )
}

#[test]
fn select_case_matches_values_lists_ranges_and_comparisons() -> R {
    let pick = |n: i32| {
        format!(
            "Select Case {n}\nCase 1\nAnswer = 10\nCase 2, 3\nAnswer = 20\nCase 4 To 6\nAnswer = 30\nCase Is >= 100\nAnswer = 40\nCase Else\nAnswer = 50\nEnd Select"
        )
    };
    for (n, expected) in [(1, 10), (2, 20), (3, 20), (4, 30), (6, 30), (100, 40), (7, 50)] {
        is(&pick(n), expected)?;
    }
    is("Select Case \"b\"\n' a comment\nCase \"a\": Answer = 1\nCase \"b\": Answer = 2\nEnd Select", 2)?;
    is("Answer = 8\nSelect Case 5\nCase 1\nAnswer = 1\nEnd Select", 8)?;
    is("Select Case True\nCase 1 > 2\nAnswer = 1\nCase 2 > 1\nAnswer = 2\nEnd Select", 2)
}

#[test]
fn the_select_subject_is_evaluated_once() -> R {
    is(
        "Dim i As Long\ni = 1\nSelect Case i\nCase 0\nCase 1\ni = 2\nSelect Case i\nCase 2\ni = i + 40\nEnd Select\nCase 2\ni = 0\nEnd Select\nAnswer = i",
        42,
    )
}

#[test]
fn an_error_in_a_loop_can_be_resumed() -> R {
    is(
        "Dim i As Long, n As Long\nOn Error Resume Next\nDo While i < 3\ni = i + 1\nn = n + 1 \\ 0\nLoop\nAnswer = i",
        3,
    )
}

#[test]
fn an_endless_loop_yields_between_slices() -> R {
    let file = SourceFile::new(SourceId(1), "test.bas".into(), "Sub Answer()\nDo\nLoop\nEnd Sub\n".into())?;
    let options = CompileOptions {
        capabilities: vm::capabilities(),
        ..Default::default()
    };
    let mut session = Session::new(compile(&file, &options)?, 100, vec![], None, Limits::default())?;
    for _ in 0..3 {
        assert_eq!(session.run_slice(&mut NoHost, 50, &mut |_| Ok(false))?, Outcome::Yielded);
    }
    Ok(())
}

#[test]
fn misplaced_statements_are_rejected() {
    for body in [
        "Exit Do",
        "Dim i As Long\nWhile i < 1\nExit Do\nWend",
        "Do While True\nLoop While True",
        "Loop",
        "Select Case 1\nAnswer = 1\nEnd Select",
    ] {
        assert!(run(body).is_err(), "{body}");
    }
}
