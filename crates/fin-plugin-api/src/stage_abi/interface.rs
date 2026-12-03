//! A pass entry's interface against the host's pipeline (stage ABI 1): the host's vertex stage
//! (`fin_stage_vs`) passes `@builtin(position)` only, and a pass has one colour target,
//! `rgba16float`. So a fragment entry takes no `@location` input (of the builtins, the ones the
//! pipeline itself supplies: `position`, `front_facing`, `sample_index`, `sample_mask`) and
//! returns one `vec4<f32>` at `@location(0)`, alone or as a struct's only member. A module
//! that breaks this passes `naga` and fails at pipeline creation, so it is refused here.

use naga::{Binding, BuiltIn, Function, Handle, Module, ScalarKind, Type, TypeInner, VectorSize};

const OUTPUT: &str = "a pass writes one vec4<f32> at @location(0), its rgba16float target";

/// Why `f`'s inputs or output do not fit the host's pipeline, if they do not.
pub(super) fn check(m: &Module, f: &Function) -> Option<String> {
    f.arguments
        .iter()
        .find_map(|a| input(m, a.ty, a.binding.as_ref(), a.name.as_deref()))
        .or_else(|| output(m, f))
}

fn input(
    m: &Module,
    ty: Handle<Type>,
    binding: Option<&Binding>,
    name: Option<&str>,
) -> Option<String> {
    let name = name.unwrap_or("an input");
    match binding {
        Some(Binding::BuiltIn(
            BuiltIn::Position { .. }
            | BuiltIn::FrontFacing
            | BuiltIn::SampleIndex
            | BuiltIn::SampleMask,
        )) => None,
        Some(Binding::BuiltIn(b)) => Some(format!(
            "{name}: @builtin {b:?} is not supplied to a stage pass"
        )),
        Some(Binding::Location { location, .. }) => Some(format!(
            "{name}: @location({location}) input, but the host's vertex stage passes \
             @builtin(position) only"
        )),
        None => match &m.types[ty].inner {
            TypeInner::Struct { members, .. } => members
                .iter()
                .find_map(|mb| input(m, mb.ty, mb.binding.as_ref(), mb.name.as_deref())),
            _ => Some(format!("{name} has no binding")),
        },
    }
}

fn vec4f(m: &Module, ty: Handle<Type>) -> bool {
    matches!(
        m.types[ty].inner,
        TypeInner::Vector { size: VectorSize::Quad, scalar }
            if scalar.kind == ScalarKind::Float && scalar.width == 4
    )
}

fn output(m: &Module, f: &Function) -> Option<String> {
    let Some(r) = &f.result else {
        return Some(format!("no output: {OUTPUT}"));
    };
    let target = match (&r.binding, &m.types[r.ty].inner) {
        (Some(b), _) => Some((r.ty, b)),
        (None, TypeInner::Struct { members, .. }) if members.len() == 1 => {
            members[0].binding.as_ref().map(|b| (members[0].ty, b))
        }
        _ => None,
    };
    match target {
        Some((
            ty,
            Binding::Location {
                location: 0,
                blend_src: None,
                ..
            },
        )) if vec4f(m, ty) => None,
        _ => Some(format!("the output does not fit: {OUTPUT}")),
    }
}
