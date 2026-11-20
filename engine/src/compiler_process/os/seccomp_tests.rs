//! Evaluates the emitted BPF program over adversarial syscall arguments.
use super::*;

fn decision(number: libc::c_long, args: [u64; 6]) -> u32 {
    decision_with_policy(
        crate::compiler_process::ProcessPolicy::LanguageServer,
        number,
        args,
    )
}

fn decision_with_policy(
    policy: crate::compiler_process::ProcessPolicy,
    number: libc::c_long,
    args: [u64; 6],
) -> u32 {
    let mut filter = Filter::new(policy);
    for index in &filter.pid_checks {
        filter.instructions[*index].k = 123;
    }
    let mut data = [0u8; 64];
    data[..4].copy_from_slice(&(number as u32).to_ne_bytes());
    #[cfg(target_arch = "x86_64")]
    data[4..8].copy_from_slice(&0xc000003eu32.to_ne_bytes());
    #[cfg(target_arch = "aarch64")]
    data[4..8].copy_from_slice(&0xc00000b7u32.to_ne_bytes());
    for (index, value) in args.into_iter().enumerate() {
        data[16 + 8 * index..24 + 8 * index].copy_from_slice(&value.to_ne_bytes());
    }
    let (mut pc, mut accumulator) = (0, 0u32);
    loop {
        let instruction = &filter.instructions[pc];
        pc += 1;
        match instruction.code {
            LOAD => {
                let offset = instruction.k as usize;
                accumulator = u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap());
            }
            AND => accumulator &= instruction.k,
            EQ => {
                pc += if accumulator == instruction.k {
                    instruction.jt
                } else {
                    instruction.jf
                } as usize;
            }
            RET => return instruction.k,
            other => panic!("Unexpected BPF instruction {other}"),
        }
    }
}

#[test]
fn self_only_syscalls_cannot_be_bypassed_by_an_allowlist_or_jump() {
    assert_eq!(
        decision(libc::SYS_prlimit64, [0; 6]),
        libc::SECCOMP_RET_ALLOW
    );
    assert_eq!(decision(libc::SYS_prlimit64, [123, 0, 0, 0, 0, 0]), DENIED);
    for syscall in [libc::SYS_kill, libc::SYS_tgkill] {
        assert_eq!(
            decision(syscall, [123, 0, 0, 0, 0, 0]),
            libc::SECCOMP_RET_ALLOW
        );
        for pid in [0, 124, (1u64 << 32) | 123] {
            assert_eq!(decision(syscall, [pid, 0, 0, 0, 0, 0]), DENIED);
        }
    }
    assert_eq!(
        decision(libc::SYS_prctl, [libc::PR_SET_NAME as u64, 0, 0, 0, 0, 0]),
        libc::SECCOMP_RET_ALLOW
    );
    assert_eq!(
        decision(
            libc::SYS_prctl,
            [libc::PR_SET_DUMPABLE as u64, 1, 0, 0, 0, 0]
        ),
        DENIED
    );
    for command in [libc::F_GETFD, libc::F_SETFL, libc::F_DUPFD_CLOEXEC] {
        assert_eq!(
            decision(libc::SYS_fcntl, [0, command as u64, 0, 0, 0, 0]),
            libc::SECCOMP_RET_ALLOW
        );
    }
    assert_eq!(
        decision(libc::SYS_fcntl, [0, libc::F_SETOWN as u64, 0, 0, 0, 0]),
        DENIED
    );
}

#[test]
fn only_private_socket_pairs_and_threads_are_available() {
    for kind in [
        libc::SOCK_DGRAM,
        libc::SOCK_SEQPACKET,
        libc::SOCK_RAW,
        libc::SOCK_STREAM | 0x100,
    ] {
        assert_eq!(
            decision(
                libc::SYS_socketpair,
                [libc::AF_UNIX as u64, kind as u64, 0, 0, 0, 0]
            ),
            DENIED
        );
    }
    assert_eq!(
        decision(
            libc::SYS_socketpair,
            [libc::AF_UNIX as u64, libc::SOCK_STREAM as u64, 1, 0, 0, 0]
        ),
        DENIED
    );
    for flags in [
        0,
        libc::SOCK_CLOEXEC,
        libc::SOCK_NONBLOCK,
        libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
    ] {
        assert_eq!(
            decision(
                libc::SYS_socketpair,
                [
                    libc::AF_UNIX as u64,
                    (libc::SOCK_STREAM | flags) as u64,
                    0,
                    0,
                    0,
                    0
                ]
            ),
            libc::SECCOMP_RET_ALLOW
        );
    }
    assert_eq!(
        decision_with_policy(
            crate::compiler_process::ProcessPolicy::Compiler,
            libc::SYS_socketpair,
            [libc::AF_UNIX as u64, libc::SOCK_STREAM as u64, 0, 0, 0, 0]
        ),
        DENIED
    );
    assert_eq!(
        decision(
            libc::SYS_socketpair,
            [libc::AF_UNIX as u64, libc::SOCK_STREAM as u64, 0, 0, 0, 0]
        ),
        libc::SECCOMP_RET_ALLOW
    );
    assert_eq!(
        decision(libc::SYS_socketpair, [libc::AF_INET as u64, 0, 0, 0, 0, 0]),
        DENIED
    );
    for syscall in [
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_io_uring_setup,
        libc::SYS_bpf,
    ] {
        assert_eq!(decision(syscall, [0; 6]), DENIED);
    }
    let thread = (libc::CLONE_VM
        | libc::CLONE_FS
        | libc::CLONE_FILES
        | libc::CLONE_SIGHAND
        | libc::CLONE_THREAD) as u64;
    assert_eq!(
        decision(libc::SYS_clone, [thread, 0, 0, 0, 0, 0]),
        libc::SECCOMP_RET_ALLOW
    );
    for flags in [
        0,
        libc::SIGCHLD as u64,
        thread | libc::CLONE_NEWUSER as u64,
        thread | (1u64 << 32),
    ] {
        assert_eq!(decision(libc::SYS_clone, [flags, 0, 0, 0, 0, 0]), DENIED);
    }
}
