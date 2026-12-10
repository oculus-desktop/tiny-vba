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
    let enums: BTreeSet<String> = modules
        .iter()
        .flat_map(|parsed| &parsed.module.enums)
        .map(ast::Name::key)
        .collect();
    if names.is_empty() && enums.is_empty() {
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
            each_declaration(&mut procedure.body, &mut |declaration| {
                declarations(std::slice::from_mut(declaration), &names);
            });
        }
    }
    if !enums.is_empty() {
        for parsed in &mut lowered {
            enumerations(&mut parsed.module, &enums);
        }
    }
    Ok(Cow::Owned(lowered))
}

/// A variable, parameter or result of an `Enum` type is a `Long`.
fn enumerations(module: &mut ast::Module, enums: &BTreeSet<String>) {
    let long = |ty: &mut Option<ast::Name>| {
        if let Some(ty) = ty
            && enums.contains(&ty.key())
        {
            ty.spelling = "Long".into();
        }
    };
    for declaration in &mut module.declarations {
        long(&mut declaration.ty);
    }
    for procedure in &mut module.procedures {
        long(&mut procedure.result_type);
        for parameter in &mut procedure.parameters {
            long(&mut parameter.ty);
        }
        each_declaration(&mut procedure.body, &mut |declaration| {
            long(&mut declaration.ty)
        });
    }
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
fn each_declaration(body: &mut [ast::Statement], apply: &mut dyn FnMut(&mut ast::Declaration)) {
    use ast::StatementKind as K;
    for statement in body {
        match &mut statement.kind {
            K::Declare(declared) => declared.iter_mut().for_each(&mut *apply),
            K::If {
                arms, otherwise, ..
            } => {
                for arm in arms {
                    each_declaration(&mut arm.body, apply);
                }
                each_declaration(otherwise, apply);
            }
            K::With { body, .. } => each_declaration(body, apply),
            K::ForEach(looped) => each_declaration(&mut looped.body, apply),
            K::For(looped) => each_declaration(&mut looped.body, apply),
            K::DoLoop(looped) => each_declaration(&mut looped.body, apply),
            K::Select(select) => {
                for arm in &mut select.arms {
                    each_declaration(&mut arm.body, apply);
                }
                each_declaration(&mut select.otherwise, apply);
            }
            _ => {}
        }
    }
}
