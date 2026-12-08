//! `Type` records, run through the compiler and VM.
use vba_compiler::{CompileOptions, compile_modules};
use vba_diagnostics::{SourceFile, SourceId};
use vba_syntax::{ModuleKind, parse};
use vba_values::Value;
use vba_vm::{Limits, NoHost, Outcome, ReturnValue, Session};

type R = Result<(), Box<dyn std::error::Error>>;

fn result_of(source: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let file = SourceFile::new(SourceId(1), "Module1".into(), source.into())?;
    let parsed = parse(&file, ModuleKind::Standard)?;
    assert!(parsed.syntax_valid(), "{:?}", parsed.diagnostics);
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

const TYPES: &str = "Private Type Item\n  Name As String\n  Qty As Long\nEnd Type\n\
Public Type Box\n  First As Item\nEnd Type\n";

#[test]
fn record_fields_work_in_variables_arrays_and_by_reference_calls() -> R {
    let source = format!(
        "{TYPES}Public Function Main() As Long\n\
         Dim items(1 To 3) As Item, one As Item, holder As Box, i As Long\n\
         For i = 1 To 3\n    items(i).Qty = i\n  Next i\n\
         With one\n    .Qty = 10\n  End With\n\
         Bump one\n\
         holder.First.Qty = 100\n\
         Main = items(1).Qty + items(3).Qty + one.Qty + holder.First.Qty\n\
         End Function\n\
         Private Sub Bump(value As Item)\n  value.Qty = value.Qty + 1\nEnd Sub\n"
    );
    assert_eq!(result_of(&source)?, Value::Long(115));
    Ok(())
}

#[test]
fn copying_a_whole_record_fails_instead_of_aliasing() {
    let source = format!(
        "{TYPES}Public Function Main() As Long\n\
         Dim a As Item, b As Item\n  a.Qty = 1\n  b = a\n  b.Qty = 2\n  Main = a.Qty\n\
         End Function\n"
    );
    assert!(result_of(&source).is_err());
}
