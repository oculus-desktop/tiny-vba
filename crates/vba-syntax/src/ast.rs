use crate::Token;
use vba_diagnostics::{SourceFile, Span, StatementId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    Document,
    Standard,
    Class,
}
#[derive(Clone, Debug)]
pub struct Module {
    pub source: SourceFile,
    /// All tokens, including whitespace, comments and physical continuations.
    pub tokens: Vec<Token>,
    pub kind: ModuleKind,
    pub attributes: Vec<Attribute>,
    /// Recognized class-export envelope, separate from authored VBA.
    pub export_header: Option<Span>,
    pub options: Vec<ModuleOption>,
    pub declarations: Vec<Declaration>,
    pub procedures: Vec<Procedure>,
    pub types: Vec<RecordType>,
    /// Names of `Enum` blocks, whose members are among the declarations.
    pub enums: Vec<Name>,
}
/// A `Type ... End Type` block.
#[derive(Clone, Debug)]
pub struct RecordType {
    pub name: Name,
    pub fields: Vec<Declaration>,
}
#[derive(Clone, Debug)]
pub struct Name {
    pub spelling: String,
    pub span: Span,
}
impl Name {
    pub fn key(&self) -> String {
        self.spelling.to_ascii_lowercase()
    }
}
#[derive(Clone, Debug)]
pub struct Attribute {
    pub owner: AttributeOwner,
    pub additional_values: Vec<Expr>,
    pub path: Vec<Name>,
    pub value: Expr,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttributeOwner {
    Module,
    Member(String),
}
#[derive(Clone, Debug)]
pub enum ModuleOption {
    Explicit(Span),
    Base { value: u8, span: Span },
    Compare { text: bool, span: Span },
    Private(Span),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Default,
    Public,
    Private,
    Friend,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcedureKind {
    Sub,
    Function,
}
#[derive(Clone, Debug)]
pub enum PropertyKind {
    Get,
    Let,
    Set,
}
#[derive(Clone, Debug)]
pub struct Procedure {
    pub event: bool,
    pub property: Option<PropertyKind>,
    pub name: Name,
    pub kind: ProcedureKind,
    pub visibility: Visibility,
    pub parameters: Vec<Parameter>,
    pub result_type: Option<Name>,
    pub body: Vec<Statement>,
    pub span: Span,
    pub end: StatementSite,
}
#[derive(Clone, Debug)]
pub struct Parameter {
    pub explicit_by_ref: bool,
    pub array: bool,
    pub param_array: bool,
    pub name: Name,
    pub by_val: bool,
    pub optional: bool,
    pub ty: Option<Name>,
    pub default: Option<Expr>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Declaration {
    pub auto_new: bool,
    pub with_events: bool,
    pub dimensions: Option<Vec<(Expr, Expr)>>,
    pub persistent: bool,
    pub name: Name,
    pub ty: Option<Name>,
    pub constant: Option<Expr>,
    pub visibility: Visibility,
    pub span: Span,
}
#[derive(Clone, Copy, Debug)]
pub struct StatementSite {
    pub id: StatementId,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Statement {
    pub site: StatementSite,
    pub kind: StatementKind,
}
#[derive(Clone, Debug)]
pub enum StatementKind {
    FormLifecycle {
        target: Expr,
        unload: bool,
    },
    RaiseEvent {
        name: Name,
        arguments: Vec<Argument>,
    },
    ReDim {
        name: Name,
        dimensions: Vec<(Expr, Expr)>,
        ty: Option<Name>,
        preserve: bool,
    },
    Erase(Name),
    Label(String),
    GoTo(String),
    OnError {
        target: Option<String>,
        resume_next: bool,
    },
    Resume {
        target: Option<String>,
        next: bool,
    },
    Declare(Vec<Declaration>),
    Assign {
        target: Expr,
        value: Expr,
        object: bool,
        explicit_let: bool,
    },
    Call {
        target: Expr,
        arguments: Vec<Argument>,
        explicit: bool,
    },
    If {
        arms: Vec<IfArm>,
        otherwise: Vec<Statement>,
        single_line: bool,
        end: Option<StatementSite>,
    },
    With {
        receiver: Expr,
        body: Vec<Statement>,
        end: StatementSite,
    },
    ForEach(Box<ForEachLoop>),
    For(Box<ForLoop>),
    DoLoop(Box<DoLoop>),
    Select(Box<SelectCase>),
    Exit(ExitKind),
    Stop,
    /// A bare `End`.
    End,
    Randomize(Option<Expr>),
}
#[derive(Clone, Debug)]
pub struct IfArm {
    pub site: StatementSite,
    pub condition: Expr,
    pub body: Vec<Statement>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitKind {
    Property,
    Sub,
    Function,
    For,
    Do,
}
#[derive(Clone, Debug)]
pub struct Argument {
    pub name: Option<Name>,
    pub value: Option<Expr>,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
    pub(crate) depth: usize,
}
#[derive(Clone, Debug)]
pub enum ExprKind {
    New(Name),
    Name(Name),
    Number(String),
    String(String),
    Boolean(bool),
    Empty,
    Null,
    Nothing,
    Parenthesized(Box<Expr>),
    Unary {
        op: String,
        value: Box<Expr>,
    },
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Member {
        target: Box<Expr>,
        name: Name,
    },
    /// A leading-dot expression inside a `With` block. The binder resolves this
    /// to the innermost enclosing `With` receiver; it never denotes `Me`.
    WithReceiver,
    Apply {
        target: Box<Expr>,
        arguments: Vec<Argument>,
    },
}

/// `Do … Loop` and `While … Wend`. At most one of `pre` and `post` is present.
#[derive(Clone, Debug)]
pub struct DoLoop {
    pub pre: Option<LoopCondition>,
    pub post: Option<LoopCondition>,
    pub body: Vec<Statement>,
    pub end: StatementSite,
    /// Written as `While … Wend`, which `Exit Do` does not leave.
    pub wend: bool,
}

#[derive(Clone, Debug)]
pub struct LoopCondition {
    pub value: Expr,
    pub until: bool,
}

#[derive(Clone, Debug)]
pub struct SelectCase {
    pub subject: Expr,
    pub arms: Vec<CaseArm>,
    pub otherwise: Vec<Statement>,
    pub end: StatementSite,
}

#[derive(Clone, Debug)]
pub struct CaseArm {
    pub site: StatementSite,
    pub tests: Vec<CaseTest>,
    pub body: Vec<Statement>,
}

#[derive(Clone, Debug)]
pub enum CaseTest {
    Value(Expr),
    Range(Expr, Expr),
    /// `Is <op> value`
    Compare(String, Expr),
}

#[derive(Clone, Debug)]
pub struct ForEachLoop {
    pub counter: Name,
    pub group: Expr,
    pub body: Vec<Statement>,
    pub next: StatementSite,
    pub next_counter: Option<Name>,
}

#[derive(Clone, Debug)]
pub struct ForLoop {
    pub counter: Name,
    pub start: Expr,
    pub limit: Expr,
    pub step: Option<Expr>,
    pub body: Vec<Statement>,
    pub next: StatementSite,
    pub next_counter: Option<Name>,
}

impl Expr {
    /// Construct a bounded scalar literal for source elaboration.
    pub fn integer_literal(span: Span, value: i32) -> Self {
        Self {
            span,
            kind: ExprKind::Number(value.to_string()),
            depth: 1,
        }
    }
}
