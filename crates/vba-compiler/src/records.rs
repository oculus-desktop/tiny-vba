//! `Type ... End Type` records, lowered to classes with public fields.
//!
//! Every variable of a record type is auto-instancing, so a field can be read or written as
//! soon as the variable or array element is declared, and records pass ByRef as in VBA.
//! Copying a whole record with `a = b` is not supported and fails like any object without a
//! default member.
use super::{Result, resource};
use std::{borrow::Cow, collections::BTreeSet};
use vba_diagnostics::{SourceFile, SourceId};
use vba_syntax as ast;

pub(crate) fn lower(modules: &[ast::ParseResult]) -> Result<Cow<'_, [ast::ParseResult]>> {
    let names: BTreeSet<String> = modules
        .iter()
        .flat_map(|parsed| &parsed.module.types)
        .map(|record| record.name.key())
        .collect();
    if names.is_empty() {
        return Ok(Cow::Borrowed(modules));
    }
    if names.len() > 128 {
        return Err(resource());
    }
    let mut next = modules
        .iter()
        .map(|parsed| parsed.module.source.id().0)
        .max()
        .unwrap_or(0);
    let mut lowered = modules.to_vec();
    for parsed in modules {
        for record in &parsed.module.types {
            let mut text = format!("Attribute VB_Name = \"{}\"\n", record.name.spelling);
            for field in &record.fields {
                let declared = parsed
                    .module
                    .source
                    .text()
                    .get(field.span.start() as usize..field.span.end() as usize)
                    .ok_or_else(resource)?;
                text.push_str("Public ");
                text.push_str(declared);
                text.push('\n');
            }
            next = next.checked_add(1).ok_or_else(resource)?;
            let source = SourceFile::new(SourceId(next), record.name.spelling.clone(), text)?;
            let class = ast::parse(&source, ast::ModuleKind::Class)?;
            if let Some(diagnostic) = class.diagnostics.first() {
                return Err(diagnostic.clone());
            }
            lowered.push(class);
        }
    }
    for parsed in &mut lowered {
        declarations(&mut parsed.module.declarations, &names);
        for procedure in &mut parsed.module.procedures {
            statements(&mut procedure.body, &names);
        }
    }
    Ok(Cow::Owned(lowered))
}

fn declarations(declared: &mut [ast::Declaration], names: &BTreeSet<String>) {
    for declaration in declared {
        if declaration.constant.is_none()
            && declaration
                .ty
                .as_ref()
                .is_some_and(|ty| names.contains(&ty.key()))
        {
            declaration.auto_new = true;
        }
    }
}

/// The parser bounds nesting depth, so recursion here is bounded too.
fn statements(body: &mut [ast::Statement], names: &BTreeSet<String>) {
    use ast::StatementKind as K;
    for statement in body {
        match &mut statement.kind {
            K::Declare(declared) => declarations(declared, names),
            K::If {
                arms, otherwise, ..
            } => {
                for arm in arms {
                    statements(&mut arm.body, names);
                }
                statements(otherwise, names);
            }
            K::With { body, .. } => statements(body, names),
            K::ForEach(looped) => statements(&mut looped.body, names),
            K::For(looped) => statements(&mut looped.body, names),
            K::DoLoop(looped) => statements(&mut looped.body, names),
            K::Select(select) => {
                for arm in &mut select.arms {
                    statements(&mut arm.body, names);
                }
                statements(&mut select.otherwise, names);
            }
            _ => {}
        }
    }
}
