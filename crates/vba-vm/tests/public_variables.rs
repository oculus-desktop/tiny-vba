//! `Public` variables of a standard module, used from other modules.
use std::error::Error;
use vba_compiler::{CompileOptions, compile_modules};
use vba_diagnostics::{SourceFile, SourceId};
use vba_syntax::{ModuleKind, parse};
use vba_values::Value;
use vba_vm::{self as vm, Limits, NoHost, Outcome, ReturnValue, Session};

type R<T = ()> = Result<T, Box<dyn Error>>;

fn run(sources: &[&str]) -> R<Value> {
    let mut modules = Vec::new();
    for (i, text) in sources.iter().enumerate() {
        let text = format!("Attribute VB_Name = \"M{i}\"\n{text}");
        let file = SourceFile::new(SourceId(i as u64 + 1), format!("M{i}.bas"), text)?;
        modules.push(parse(&file, ModuleKind::Standard)?);
    }
    let options = CompileOptions {
        capabilities: vm::capabilities(),
        ..Default::default()
    };
    let program = compile_modules(&modules, &options)?;
    let mut session = Session::new(program, 100, vec![], None, Limits::default())?;
    match session.run_slice(&mut NoHost, 1000, &mut |_| Ok(false))? {
        Outcome::Completed(ReturnValue::Function(value)) => Ok(value),
        other => Err(format!("{other:?}").into()),
    }
}

#[test]
fn one_module_writes_what_another_reads() -> R {
    let value = run(&[
        "Option Explicit\nPublic total As Long\nPublic Function Answer() As Long\nStore\nAnswer = total\nEnd Function\n",
        "Option Explicit\nPublic Sub Store()\ntotal = total + 7\nEnd Sub\n",
    ])?;
    assert_eq!(value, Value::Long(7));
    Ok(())
}

#[test]
fn arrays_are_shared_too() -> R {
    let value = run(&[
        "Public Function Answer() As Long\nStore\nAnswer = marks(2)\nEnd Function\n",
        "Public marks(1 To 3) As Long\nPublic Sub Store()\nmarks(2) = 5\nEnd Sub\n",
    ])?;
    assert_eq!(value, Value::Long(5));
    Ok(())
}

#[test]
fn nearer_names_win_and_private_ones_stay_private() -> R {
    let value = run(&[
        "Public Function Answer() As Long\nDim total As Long\ntotal = 1\nStore\nAnswer = total\nEnd Function\n",
        "Public total As Long\nPublic Sub Store()\ntotal = 9\nEnd Sub\n",
    ])?;
    assert_eq!(value, Value::Long(1));
    assert!(
        run(&[
            "Option Explicit\nPublic Function Answer() As Long\nAnswer = hidden\nEnd Function\n",
            "Private hidden As Long\n",
        ])
        .is_err()
    );
    Ok(())
}
