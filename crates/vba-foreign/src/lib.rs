//! Owned, host-neutral M0 invocation/suspension prototype. No Office catalogue or ambient IO.
#![forbid(unsafe_code)]
mod references;
pub use references::{
    ReferenceConstant, ReferenceLibrary, ReferenceSet, ReferenceType, ReferenceTypeKind,
};
use vba_diagnostics::Diagnostic;
use vba_values::{Location, Locations, ObjectRef, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvokeKind {
    DefaultGet,
    DefaultLet,
    DefaultSet,
    Enumerate,
    Call,
    Get,
    Let,
    Set,
}
#[derive(Clone, Debug, PartialEq)]
pub enum ArgumentValue {
    Omitted,
    ByVal(Value),
    ByRef(Location),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Argument {
    pub name: Option<String>,
    pub value: ArgumentValue,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Invocation {
    pub kind: InvokeKind,
    pub target: ObjectRef,
    pub member: String,
    pub arguments: Vec<Argument>,
}
/// Host receives snapshots and may use a transient read-only project view during
/// dispatch. It never retains a VM/document borrow or a writable location.
#[derive(Clone, Debug, PartialEq)]
pub struct HostArgument {
    pub name: Option<String>,
    pub value: Value,
    pub by_ref: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct HostCall {
    pub kind: InvokeKind,
    pub target: ObjectRef,
    pub member: String,
    pub arguments: Vec<HostArgument>,
}
/// Bounded request for a VBA intrinsic whose effect belongs to the embedding.
/// Omitted slots stay distinct from supplied `Value::Missing` arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct HostIntrinsicCall {
    pub intrinsic: String,
    pub arguments: Vec<Option<Value>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForeignError {
    pub number: i32,
    pub description: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    pub value: Value,
    /// Argument indexes, in write order. Aliased locations observe the last write.
    pub writes: Vec<(usize, Value)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Complete(Completion),
    Error(ForeignError),
    Wait(u64),
}
/// Transient, read-only inspection of canonical project objects during one host call.
/// Queries never construct objects, execute getters or retain locations. Implementations
/// enforce their work/payload limits and reject stale/foreign handles and private fields.
pub trait ProjectObjectView {
    fn instances(&self, class: &str) -> Result<Vec<ObjectRef>, ForeignError>;
    fn public_field(&self, object: ObjectRef, field: &str) -> Result<Value, ForeignError>;
}
pub trait Host {
    fn protocol(&self) -> ProtocolVersion {
        PROTOCOL_VERSION
    }
    /// Stable identity, unique per host instance during the embedding session.
    fn identity(&self) -> u64;
    fn invoke(&mut self, call: HostCall) -> Reply;
    fn invoke_with_project(&mut self, call: HostCall, _objects: &dyn ProjectObjectView) -> Reply {
        self.invoke(call)
    }
    /// Host policy and capability boundary for environment, prompt, file, settings,
    /// and late-bound intrinsic operations. The default refuses the operation.
    /// Providers must allowlist each operation, bound result sizes, and validate
    /// object handles (including host identity and lifetime) before CallByName.
    fn invoke_intrinsic(&mut self, call: HostIntrinsicCall) -> Reply {
        Reply::Error(ForeignError {
            number: 5,
            description: format!("intrinsic host service unavailable: {}", call.intrinsic),
        })
    }
    /// Optional read-only data epoch for an existing object. Validate full handle
    /// identity/lifetime and return None unless every relevant data change changes
    /// the epoch. Never execute getters/user code, perform IO or activate objects.
    fn object_revision(&mut self, _target: ObjectRef) -> Result<Option<u64>, ForeignError> {
        Ok(None)
    }
    /// The application object a document module stands for (`ThisWorkbook`, a sheet's
    /// code name). The default has none, which leaves only the module's own members.
    fn document_object(&mut self, _code_name: &str) -> Option<ObjectRef> {
        None
    }
    fn resume(&mut self, token: u64) -> Reply;
    fn cancel(&mut self, token: u64);
}
/// Read-only, bounded type query over the embedding's existing object store.
/// Implementations must check full handle identity/lifetime and never invoke VBA,
/// properties, user code, IO or COM activation. No object registry is owned here.
pub trait ObjectTypeResolver: std::fmt::Debug + Send + Sync {
    fn identity(&self) -> u64;
    fn supports_type(
        &self,
        object: ObjectRef,
        expected: &vba_values::NominalType,
    ) -> Result<bool, ForeignError>;
    /// Optional runtime type spelling from the existing object store. Overrides must
    /// validate the full handle even when returning None. Names must be nonempty, at most 255
    /// UTF-16 units, and contain no control characters. Never invoke properties,
    /// VBA, IO or object activation. None preserves the generic Object result.
    fn runtime_type_name(&self, _object: ObjectRef) -> Result<Option<String>, ForeignError> {
        Ok(None)
    }
    /// Whether a public default value getter accepts zero arguments. Overrides
    /// validate full identity/lifetime, including when returning false, and never
    /// execute a getter, VBA, IO or activation. Actual reads use normal host calls.
    /// The default preserves opaque-object inspection for unadapted hosts.
    fn has_default_value(&self, _object: ObjectRef) -> Result<bool, ForeignError> {
        Ok(false)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Complete(Value),
    Error(ForeignError),
    Suspended,
}
struct Pending {
    host: u64,
    waits: usize,
    token: u64,
    locations: Vec<Option<Location>>,
}
/// One outstanding call per session. Caller must cancel before close/disconnect.
/// The host must preserve successful side effects across errors/cancellation; no macro rollback.
#[derive(Default)]
pub struct Session {
    pending: Option<Pending>,
}
impl Session {
    pub fn pending_token(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.token)
    }
    pub fn is_suspended(&self) -> bool {
        self.pending.is_some()
    }
    pub fn invoke(
        &mut self,
        host: &mut impl Host,
        invocation: Invocation,
        store: &mut Locations,
    ) -> Result<Outcome, Diagnostic> {
        self.invoke_checked(host, invocation, store, &mut |_, _| Ok(()))
    }
    pub fn invoke_intrinsic(
        &mut self,
        host: &mut impl Host,
        call: HostIntrinsicCall,
        store: &mut Locations,
    ) -> Result<Outcome, Diagnostic> {
        self.invoke_intrinsic_checked(host, call, store, &mut |_, _| Ok(()))
    }
    /// Host intrinsics use the same precommit result accounting as member calls.
    pub fn invoke_intrinsic_checked(
        &mut self,
        host: &mut impl Host,
        call: HostIntrinsicCall,
        store: &mut Locations,
        validate: &mut impl FnMut(Option<Location>, &Value) -> Result<(), Diagnostic>,
    ) -> Result<Outcome, Diagnostic> {
        check_protocol(host.protocol())?;
        if self.pending.is_some() {
            return Err(protocol("call already suspended"));
        }
        if host.protocol().minor < 1 {
            return Err(protocol("host protocol lacks intrinsic operation support"));
        }
        if call.intrinsic.is_empty()
            || call.intrinsic.len() > 64
            || !call.intrinsic.is_ascii()
            || !call
                .intrinsic
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            || !call
                .intrinsic
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'$')
            || call.arguments.len() > 256
        {
            return Err(protocol("invalid intrinsic request or argument budget"));
        }
        let mut payload = 0_usize;
        for value in call.arguments.iter().flatten() {
            value.validate()?;
            payload = payload
                .checked_add(value.payload_bytes())
                .ok_or_else(|| protocol("intrinsic payload budget exceeded"))?;
            if payload > 8 * 1024 * 1024 {
                return Err(protocol("intrinsic payload budget exceeded"));
            }
        }
        let reply = host.invoke_intrinsic(call);
        self.accept(reply, Vec::new(), store, host.identity(), 0, validate)
    }
    pub fn invoke_checked(
        &mut self,
        host: &mut impl Host,
        invocation: Invocation,
        store: &mut Locations,
        validate: &mut impl FnMut(Option<Location>, &Value) -> Result<(), Diagnostic>,
    ) -> Result<Outcome, Diagnostic> {
        self.invoke_checked_using(host, invocation, store, validate, &mut |host, call, _| {
            host.invoke(call)
        })
    }
    /// Uses the same validation/writeback path with a transient host dispatcher.
    pub fn invoke_checked_using<H: Host>(
        &mut self,
        host: &mut H,
        invocation: Invocation,
        store: &mut Locations,
        validate: &mut impl FnMut(Option<Location>, &Value) -> Result<(), Diagnostic>,
        dispatch: &mut impl FnMut(&mut H, HostCall, &Locations) -> Reply,
    ) -> Result<Outcome, Diagnostic> {
        check_protocol(host.protocol())?;
        if self.pending.is_some() {
            return Err(protocol("call already suspended"));
        }
        if invocation.target.host != host.identity() {
            return Err(protocol("target belongs to another host"));
        }
        if (invocation.member.is_empty()
            != matches!(
                invocation.kind,
                InvokeKind::DefaultGet
                    | InvokeKind::DefaultLet
                    | InvokeKind::DefaultSet
                    | InvokeKind::Enumerate
            ))
            || invocation.member.len() > 256
            || invocation.arguments.len() > 256
        {
            return Err(protocol("invalid member or argument budget"));
        }
        let mut arguments = Vec::new();
        let mut locations = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for arg in invocation.arguments {
            if let Some(name) = &arg.name {
                if name.is_empty()
                    || name.len() > 256
                    || names.iter().any(|n| n.eq_ignore_ascii_case(name))
                {
                    return Err(protocol("invalid or duplicate argument name"));
                }
                names.push(name.clone());
            } else if !names.is_empty() {
                return Err(protocol("positional argument follows named argument"));
            }
            let (value, location) = match arg.value {
                ArgumentValue::Omitted => (Value::Missing, None),
                ArgumentValue::ByVal(value) => (value, None),
                ArgumentValue::ByRef(location) => (store.read(location)?.clone(), Some(location)),
            };
            value.validate()?;
            arguments.push(HostArgument {
                name: arg.name,
                value,
                by_ref: location.is_some(),
            });
            locations.push(location);
        }
        let reply = dispatch(
            host,
            HostCall {
                kind: invocation.kind,
                target: invocation.target,
                member: invocation.member,
                arguments,
            },
            store,
        );
        self.accept(reply, locations, store, host.identity(), 0, validate)
    }
    pub fn resume(
        &mut self,
        host: &mut impl Host,
        store: &mut Locations,
    ) -> Result<Outcome, Diagnostic> {
        self.resume_checked(host, store, &mut |_, _| Ok(()))
    }
    pub fn resume_checked(
        &mut self,
        host: &mut impl Host,
        store: &mut Locations,
        validate: &mut impl FnMut(Option<Location>, &Value) -> Result<(), Diagnostic>,
    ) -> Result<Outcome, Diagnostic> {
        self.check_host(host)?;
        let pending = self
            .pending
            .take()
            .ok_or_else(|| protocol("no suspended call"))?;
        // Validate lifetimes before asking the host to perform more work.
        for location in pending.locations.iter().flatten() {
            if let Err(error) = store.read(*location) {
                host.cancel(pending.token);
                return Err(error);
            }
        }
        if pending.waits >= 1024 {
            host.cancel(pending.token);
            return Err(protocol("suspension budget exceeded"));
        }
        let reply = host.resume(pending.token);
        self.accept(
            reply,
            pending.locations,
            store,
            pending.host,
            pending.waits,
            validate,
        )
    }
    fn check_host(&self, host: &impl Host) -> Result<(), Diagnostic> {
        check_protocol(host.protocol())?;
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.host != host.identity())
        {
            return Err(protocol("pending call belongs to another host"));
        }
        Ok(())
    }
    pub fn cancel(&mut self, host: &mut impl Host) -> Result<bool, Diagnostic> {
        self.check_host(host)?;
        if let Some(pending) = self.pending.take() {
            host.cancel(pending.token);
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn accept(
        &mut self,
        reply: Reply,
        locations: Vec<Option<Location>>,
        store: &mut Locations,
        host: u64,
        waits: usize,
        validate: &mut impl FnMut(Option<Location>, &Value) -> Result<(), Diagnostic>,
    ) -> Result<Outcome, Diagnostic> {
        match reply {
            Reply::Wait(token) => {
                self.pending = Some(Pending {
                    host,
                    waits: waits + 1,
                    token,
                    locations,
                });
                Ok(Outcome::Suspended)
            }
            Reply::Error(error) => {
                if error.number == 0 || error.description.len() > 65536 {
                    return Err(protocol("host error budget exceeded"));
                }
                Ok(Outcome::Error(error))
            }
            Reply::Complete(completion) => {
                completion.value.validate()?;
                validate(None, &completion.value)?;
                if completion.writes.len() > 256 {
                    return Err(protocol("write budget exceeded"));
                }
                // Validate the entire patch before any VM write. Host effects are already committed.
                for (index, value) in &completion.writes {
                    let location = locations
                        .get(*index)
                        .copied()
                        .flatten()
                        .ok_or_else(|| protocol("write to non-ByRef argument"))?;
                    store.read(location)?;
                    value.validate()?;
                    validate(Some(location), value)?;
                }
                for (index, value) in completion.writes {
                    let location = locations
                        .get(index)
                        .copied()
                        .flatten()
                        .ok_or_else(|| protocol("invalid write index"))?;
                    store.write(location, value)?;
                }
                Ok(Outcome::Complete(completion.value))
            }
        }
    }
}
fn protocol(message: &str) -> Diagnostic {
    Diagnostic::new("VBA0006", message)
}

/// Native Rust host contract; not a C ABI or a serialized representation.
pub const API_VERSION: u32 = 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}
pub const PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion { major: 1, minor: 1 };
pub fn check_protocol(version: ProtocolVersion) -> Result<(), Diagnostic> {
    if version.major != PROTOCOL_VERSION.major || version.minor > PROTOCOL_VERSION.minor {
        return Err(protocol("incompatible native host protocol"));
    }
    Ok(())
}
/// An embedding-supplied source name; None exposes the root object itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub name: String,
    pub root: String,
    pub member: Option<String>,
    pub kind: InvokeKind,
}
pub fn validate_imports(imports: &[Import]) -> Result<(), Diagnostic> {
    if imports.len() > 64 {
        return Err(protocol("host import budget exceeded"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for import in imports {
        for name in [&import.name, &import.root]
            .into_iter()
            .chain(import.member.as_ref())
        {
            if name.is_empty()
                || name.len() > 128
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || !name
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphabetic())
            {
                return Err(protocol("invalid host import name"));
            }
        }
        if !seen.insert(import.name.to_ascii_lowercase())
            || !matches!(import.kind, InvokeKind::Call | InvokeKind::Get)
        {
            return Err(protocol("duplicate or invalid host import"));
        }
    }
    Ok(())
}
