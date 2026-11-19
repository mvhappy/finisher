//! Test builds only: runs a compiled [`Filters`] on a `seccomp_data` the way the kernel does,
//! so the unit tests check what the programs answer, not how they are written (spec §16.2).
//! It knows only the classic-BPF instructions `seccompiler` emits and panics on any other.

use super::{Answer, Filters};

/// What the filter as a whole answers for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Kill,
    Errno(i32),
}

/// `AUDIT_ARCH_*` values (`linux/audit.h`).
pub const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
pub const AUDIT_ARCH_I386: u32 = 0x4000_0003;
pub const AUDIT_ARCH_AARCH64: u32 = 0xc000_00b7;
pub const AUDIT_ARCH_ARM: u32 = 0x4000_0028;

/// This build's `AUDIT_ARCH_*`.
pub fn native_arch() -> u32 {
    match std::env::consts::ARCH {
        "x86_64" => AUDIT_ARCH_X86_64,
        "aarch64" => AUDIT_ARCH_AARCH64,
        "riscv64" => 0xc000_00f3,
        other => panic!("no AUDIT_ARCH for {other}"),
    }
}

/// `struct seccomp_data` in this build's byte order.
fn data(nr: i64, arch: u32, args: [u64; 6]) -> [u8; 64] {
    let mut d = [0u8; 64];
    d[0..4].copy_from_slice(&(nr as u32).to_ne_bytes());
    d[4..8].copy_from_slice(&arch.to_ne_bytes());
    for (i, a) in args.iter().enumerate() {
        d[16 + 8 * i..24 + 8 * i].copy_from_slice(&a.to_ne_bytes());
    }
    d
}

/// One program's return value.
fn run(prog: &[seccompiler::sock_filter], d: &[u8; 64]) -> u32 {
    let (mut a, mut pc) = (0u32, 0usize);
    loop {
        let i = &prog[pc];
        pc += 1;
        let jump = |cond: bool| if cond { i.jt as usize } else { i.jf as usize };
        match i.code {
            // BPF_LD | BPF_W | BPF_ABS
            0x20 => {
                let k = i.k as usize;
                a = u32::from_ne_bytes(d[k..k + 4].try_into().unwrap());
            }
            // BPF_ALU | BPF_AND | BPF_K
            0x54 => a &= i.k,
            // BPF_JMP | BPF_JA
            0x05 => pc += i.k as usize,
            // BPF_JMP | BPF_JEQ / JGT / JGE / JSET | BPF_K
            0x15 => pc += jump(a == i.k),
            0x25 => pc += jump(a > i.k),
            0x35 => pc += jump(a >= i.k),
            0x45 => pc += jump(a & i.k != 0),
            // BPF_RET | BPF_K
            0x06 => return i.k,
            c => panic!("instruction {c:#x} is not one seccompiler emits"),
        }
    }
}

/// Runs every program and keeps the strongest answer, as `seccomp_run_filters` does (the
/// action compared as a signed number: kill-process is the smallest).
pub fn evaluate(f: &Filters, nr: i64, arch: u32, args: [u64; 6]) -> Verdict {
    let d = data(nr, arch, args);
    let mut best = libc::SECCOMP_RET_ALLOW;
    for (_, p) in f.programs() {
        let r = run(p, &d);
        let action = |v: u32| (v & libc::SECCOMP_RET_ACTION_FULL) as i32;
        if action(r) < action(best) {
            best = r;
        }
    }
    match best & libc::SECCOMP_RET_ACTION_FULL {
        libc::SECCOMP_RET_ALLOW => Verdict::Allow,
        libc::SECCOMP_RET_KILL_PROCESS => Verdict::Kill,
        libc::SECCOMP_RET_ERRNO => Verdict::Errno((best & libc::SECCOMP_RET_DATA) as i32),
        other => panic!("unexpected action {other:#x}"),
    }
}

/// [`evaluate`] for a native call.
pub fn call(f: &Filters, nr: libc::c_long, args: [u64; 6]) -> Verdict {
    evaluate(f, i64::from(nr), native_arch(), args)
}

/// Each program's answer, for a program-level check.
pub fn answers(f: &Filters) -> Vec<Answer> {
    f.programs().map(|(a, _)| a).collect()
}
