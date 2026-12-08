//! Everyday language forms, run through the compiler and VM.
use vba_compiler::{CompileOptions, compile_modules};
use vba_diagnostics::{SourceFile, SourceId};
use vba_syntax::{ModuleKind, parse};
use vba_values::{Value, VbaString};
use vba_vm::{Limits, NoHost, Outcome, ReturnValue, Session};

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Runs `Main`, a Function, in a standard module holding `source`.
fn result_of(source: &str) -> R<Value> {
    let file = SourceFile::new(SourceId(1), "Module1".into(), source.into())?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    if let Some(diagnostic) = parsed.diagnostics.first() {
        return Err(format!("{diagnostic:?}").into());
    }
    let program = compile_modules(
        &[parsed],
        &CompileOptions {
            entry: "Main".into(),
            capabilities: vba_vm::capabilities(),
            ..Default::default()
        },
    )?;
    let mut session = Session::new(program, 1, Vec::new(), None, Limits::default())?;
    for _ in 0..1000 {
        match session.run_slice(&mut NoHost, 64, &mut |_| Ok(false))? {
            Outcome::Completed(ReturnValue::Function(value)) => return Ok(value),
            Outcome::Yielded => {}
            other => return Err(format!("{other:?}").into()),
        }
    }
    Err("did not finish".into())
}

/// `body` fills `Main` as text.
#[track_caller]
fn text(body: &str, expected: &str) {
    let source = format!("Option Explicit\nPublic Function Main() As String\n{body}\nEnd Function\n");
    match (result_of(&source), VbaString::from_utf8(expected)) {
        (Ok(value), Ok(expected)) => assert_eq!(value, Value::String(expected), "{body}"),
        (result, _) => panic!("{body}: {result:?}"),
    }
}

#[test]
fn text_and_colour_constants_have_their_values() {
    text(
        r#"Main = Len("a" & vbCrLf & "b") & "," & Len(vbTab) & "," & vbGreen & "," & Len(vbNullString)"#,
        "4,1,65280,0",
    );
}

#[test]
fn for_loops_count_in_the_direction_of_the_step() {
    text(
        "Dim i As Long, s As Long\nFor i = 5 To 1 Step -2\nMain = Main & i\nNext\ns = 3\nFor i = 1 To 7 Step s\nMain = Main & i\nNext\nFor i = 1 To 3 Step -1\nMain = Main & \"never\"\nNext",
        "531147",
    );
}

#[test]
fn literals_of_every_common_form_are_read() {
    text(
        "Main = &HFF & \",\" & &HFFFF & \",\" & &H10000 & \",\" & &O17 & \",\" & 2# * 3! & \",\" & CLng(#1/31/2026#) & \",\" & CLng(#12:00:00 PM# * 24)",
        "255,-1,65536,15,6,46053,12",
    );
}

#[test]
fn conditional_compilation_keeps_only_the_taken_branch() {
    text(
        "#Const Extra = True\n#If Mac Then\nMain = \"mac\" nonsense here\n#ElseIf Win64 And Extra Then\n#If Not VBA7 Then\nMain = \"old\"\n#Else\nMain = \"win\"\n#End If\n#Else\nMain = \"other\"\n#End If",
        "win",
    );
}

#[test]
fn continued_comments_print_lists_type_characters_and_plain_names() {
    text(
        "Dim s$, n%, Error As Long, Line As Long\n' a note _\nthat goes on\nDebug.Print 1; 2, 3;\ns$ = \"a\"\nn = 4\nError = 5\nLine = 6\nMain = s & n% & Error & Line",
        "a456",
    );
}

#[test]
fn like_matches_wildcards_classes_and_digits() {
    text(
        "Main = (\"report-07\" Like \"re*-##\") & (\"a1\" Like \"[a-c]?\") & (\"d1\" Like \"[!a-c]#\") & (\"abc\" Like \"a[]bc\") & (\"abc\" Like \"A*\") & (\"x*y\" Like \"x[*]y\")",
        "TrueTrueTrueTrueFalseTrue",
    );
}

#[test]
fn enums_count_up_and_can_be_qualified() {
    let value = result_of(
        "Option Explicit\nPublic Enum Colour\n  Red = 2\n  Green\n  Blue = 10\n  Pink\nEnd Enum\nPublic Function Main() As String\nDim c As Colour\nc = Colour.Green\nMain = Red & c & Colour.Pink & Pick(Blue)\nEnd Function\nPrivate Function Pick(ByVal c As Colour) As Colour\nPick = c\nEnd Function",
    );
    assert_eq!(
        value.unwrap(),
        vba_values::Value::String(vba_values::VbaString::from_utf8("231110").unwrap())
    );
}

#[test]
fn type_of_and_end_work() {
    text("Dim v As Variant\nv = 1\nMain = TypeOf v Is Integer", "True");
    let value = result_of(
        "Public Function Main() As String\nMain = \"before\"\nStopAll\nMain = \"after\"\nEnd Function\nPrivate Sub StopAll()\nEnd\nEnd Sub",
    );
    assert!(value.is_err(), "End returns no result: {value:?}");
}

#[test]
fn constants_can_be_passed_where_a_parameter_is_by_reference() {
    let value = result_of(
        "Option Explicit\nPrivate Const LIMIT As Long = 5\nPublic Function Main() As String\nMain = Show(LIMIT, vbCr) & LIMIT\nEnd Function\nPrivate Function Show(n As Variant, s As String) As String\nn = n + 1\nShow = n & Len(s)\nEnd Function",
    );
    assert_eq!(
        value.unwrap(),
        vba_values::Value::String(vba_values::VbaString::from_utf8("615").unwrap())
    );
}

#[test]
fn optional_without_default_array_arguments_and_redim_declare() {
    let value = result_of(
        "Option Explicit\nPublic Function Main() As String\nReDim a(2) As Long\na(1) = 7\nMain = Pick(a()) & Pad() & Pad(\"x\", 2, True)\nEnd Function\nPrivate Function Pick(v() As Long) As Long\nPick = v(1)\nEnd Function\nPrivate Function Pad(Optional s As String, Optional n As Long, Optional flag As Boolean) As String\nPad = \"[\" & s & n & flag & \"]\"\nEnd Function",
    );
    assert_eq!(
        value.unwrap(),
        vba_values::Value::String(vba_values::VbaString::from_utf8("7[0False][x2True]").unwrap())
    );
}
