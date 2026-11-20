//! Allowlisted Linux syscalls for a virtual-source compiler or stdio LSP.
//! Unknown ABIs/syscalls, network sockets and cross-process access fail.
#![allow(
    unsafe_code,
    reason = "installs the seccomp filter with the seccomp syscall through libc"
)]

use libc::{sock_filter, sock_fprog};

const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const EQ: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const AND: u16 = (libc::BPF_ALU | libc::BPF_AND | libc::BPF_K) as u16;
const RET: u16 = (libc::BPF_RET | libc::BPF_K) as u16;
const DENIED: u32 = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;

fn op(code: u16, k: u32) -> sock_filter {
    sock_filter {
        code,
        jt: 0,
        jf: 0,
        k,
    }
}
fn test(number: libc::c_long, skip: u8) -> sock_filter {
    sock_filter {
        code: EQ,
        jt: 0,
        jf: skip,
        k: number as u32,
    }
}

pub(super) struct Filter {
    instructions: Vec<sock_filter>,
    pid_checks: Vec<usize>,
}

impl Filter {
    pub fn new(policy: crate::compiler_process::ProcessPolicy) -> Self {
        #[cfg(target_arch = "x86_64")]
        const ARCH: u32 = 0xc000003e;
        #[cfg(target_arch = "aarch64")]
        const ARCH: u32 = 0xc00000b7;
        let mut code = vec![
            op(LOAD, 4),
            sock_filter {
                code: EQ,
                jt: 1,
                jf: 0,
                k: ARCH,
            },
            op(RET, libc::SECCOMP_RET_KILL_PROCESS),
            op(LOAD, 0),
        ];
        let mut pid_checks = Vec::new();
        // clone3 hides flags behind a pointer. ENOSYS lets libc use clone,
        // whose visible flags can be checked without dereferencing user memory.
        code.extend([
            test(libc::SYS_clone3, 1),
            op(RET, libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32),
        ]);
        let required = (libc::CLONE_VM
            | libc::CLONE_FS
            | libc::CLONE_FILES
            | libc::CLONE_SIGHAND
            | libc::CLONE_THREAD) as u32;
        let allowed = required
            | (libc::CLONE_SYSVSEM
                | libc::CLONE_SETTLS
                | libc::CLONE_PARENT_SETTID
                | libc::CLONE_CHILD_CLEARTID
                | libc::CLONE_CHILD_SETTID) as u32;
        code.extend([
            test(libc::SYS_clone, 10),
            op(LOAD, 20),
            sock_filter {
                code: EQ,
                jt: 1,
                jf: 0,
                k: 0,
            },
            op(RET, DENIED),
            op(LOAD, 16),
            op(AND, !allowed),
            sock_filter {
                code: EQ,
                jt: 1,
                jf: 0,
                k: 0,
            },
            op(RET, DENIED),
            op(LOAD, 16),
            op(AND, required),
            sock_filter {
                code: EQ,
                jt: 0,
                jf: 1,
                k: required,
            },
            op(RET, libc::SECCOMP_RET_ALLOW),
            op(RET, DENIED),
        ]);
        // Correct the branch to skip the entire clone block.
        let clone_start = 6;
        code[clone_start].jf = 12;
        code.push(op(LOAD, 0));
        for syscall in [libc::SYS_tgkill, libc::SYS_kill] {
            code.push(test(syscall, 6));
            code.push(op(LOAD, 20));
            code.push(sock_filter {
                code: EQ,
                jt: 1,
                jf: 0,
                k: 0,
            });
            code.push(op(RET, DENIED));
            code.push(op(LOAD, 16));
            pid_checks.push(code.len());
            code.push(sock_filter {
                code: EQ,
                jt: 0,
                jf: 1,
                k: 0,
            });
            code.push(op(RET, libc::SECCOMP_RET_ALLOW));
            code.push(op(RET, DENIED));
            let start = code.len() - 8;
            code[start].jf = 7;
            code.push(op(LOAD, 0));
        }
        // prlimit64 may observe/change only this process. Hard limits cannot
        // be raised after no_new_privs and the initial hard limits are set.
        code.extend([
            test(libc::SYS_prlimit64, 4),
            op(LOAD, 16),
            sock_filter {
                code: EQ,
                jt: 0,
                jf: 1,
                k: 0,
            },
            op(RET, libc::SECCOMP_RET_ALLOW),
            op(RET, DENIED),
            op(LOAD, 0),
        ]);
        code.extend([
            test(libc::SYS_prctl, 6),
            op(LOAD, 16),
            sock_filter {
                code: EQ,
                jt: 3,
                jf: 0,
                k: libc::PR_SET_NAME as u32,
            },
            sock_filter {
                code: EQ,
                jt: 2,
                jf: 0,
                k: libc::PR_GET_NAME as u32,
            },
            op(RET, DENIED),
            op(RET, DENIED),
            op(RET, libc::SECCOMP_RET_ALLOW),
            op(LOAD, 0),
        ]);
        // Tokio needs only an unnamed Unix stream pair. Datagram pairs can
        // sendto() pathname sockets without socket()/bind()/connect(), so they
        // must stay denied even when filesystem access is confined.
        if policy.is_language_server() {
            code.extend([
                test(libc::SYS_socketpair, 11),
                op(LOAD, 16),
                sock_filter {
                    code: EQ,
                    jt: 1,
                    jf: 0,
                    k: libc::AF_UNIX as u32,
                },
                op(RET, DENIED),
                op(LOAD, 24),
                op(AND, !(libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK) as u32),
                sock_filter {
                    code: EQ,
                    jt: 1,
                    jf: 0,
                    k: libc::SOCK_STREAM as u32,
                },
                op(RET, DENIED),
                op(LOAD, 32),
                sock_filter {
                    code: EQ,
                    jt: 0,
                    jf: 1,
                    k: 0,
                },
                op(RET, libc::SECCOMP_RET_ALLOW),
                op(RET, DENIED),
                op(LOAD, 0),
            ]);
            for syscall in [
                libc::SYS_sendto,
                libc::SYS_recvfrom,
                libc::SYS_sendmsg,
                libc::SYS_recvmsg,
                libc::SYS_getsockopt,
                libc::SYS_setsockopt,
                libc::SYS_getsockname,
                libc::SYS_getpeername,
                libc::SYS_shutdown,
            ] {
                code.extend([test(syscall, 1), op(RET, libc::SECCOMP_RET_ALLOW)]);
            }
        }
        for syscall in [
            libc::SYS_read,
            libc::SYS_write,
            libc::SYS_readv,
            libc::SYS_writev,
            libc::SYS_pread64,
            libc::SYS_close,
            libc::SYS_lseek,
            libc::SYS_fstat,
            libc::SYS_newfstatat,
            libc::SYS_openat,
            libc::SYS_readlinkat,
            libc::SYS_getdents64,
            libc::SYS_faccessat,
            libc::SYS_faccessat2,
            libc::SYS_statx,
            libc::SYS_getcwd,
            libc::SYS_mmap,
            libc::SYS_mprotect,
            libc::SYS_munmap,
            libc::SYS_brk,
            libc::SYS_mremap,
            libc::SYS_madvise,
            libc::SYS_rt_sigaction,
            libc::SYS_rt_sigprocmask,
            libc::SYS_rt_sigreturn,
            libc::SYS_sigaltstack,
            libc::SYS_futex,
            libc::SYS_futex_waitv,
            libc::SYS_set_tid_address,
            libc::SYS_set_robust_list,
            libc::SYS_rseq,
            libc::SYS_sched_yield,
            libc::SYS_sched_getaffinity,
            libc::SYS_sched_getparam,
            libc::SYS_sched_getscheduler,
            libc::SYS_getpid,
            libc::SYS_gettid,
            libc::SYS_getppid,
            libc::SYS_getuid,
            libc::SYS_geteuid,
            libc::SYS_getgid,
            libc::SYS_getegid,
            libc::SYS_getgroups,
            libc::SYS_clock_gettime,
            libc::SYS_clock_getres,
            libc::SYS_gettimeofday,
            libc::SYS_nanosleep,
            libc::SYS_clock_nanosleep,
            libc::SYS_getrandom,
            libc::SYS_uname,
            libc::SYS_sysinfo,
            libc::SYS_getrusage,
            libc::SYS_getrlimit,
            libc::SYS_setrlimit,
            libc::SYS_ppoll,
            libc::SYS_pselect6,
            libc::SYS_epoll_create1,
            libc::SYS_epoll_ctl,
            libc::SYS_epoll_pwait,
            libc::SYS_eventfd2,
            libc::SYS_pipe2,
            libc::SYS_dup,
            libc::SYS_dup3,
            libc::SYS_execve,
            libc::SYS_exit,
            libc::SYS_exit_group,
            libc::SYS_restart_syscall,
        ] {
            code.extend([test(syscall, 1), op(RET, libc::SECCOMP_RET_ALLOW)]);
        }
        #[cfg(target_arch = "x86_64")]
        for syscall in [
            libc::SYS_open,
            libc::SYS_stat,
            libc::SYS_lstat,
            libc::SYS_access,
            libc::SYS_readlink,
            libc::SYS_arch_prctl,
            libc::SYS_poll,
            libc::SYS_select,
            libc::SYS_epoll_wait,
            libc::SYS_time,
            libc::SYS_dup2,
            libc::SYS_pipe,
        ] {
            code.extend([test(syscall, 1), op(RET, libc::SECCOMP_RET_ALLOW)]);
        }
        code.push(test(libc::SYS_fcntl, 15));
        code.push(op(LOAD, 24));
        for command in [
            libc::F_GETFD,
            libc::F_SETFD,
            libc::F_GETFL,
            libc::F_SETFL,
            libc::F_DUPFD,
            libc::F_DUPFD_CLOEXEC,
        ] {
            code.extend([
                sock_filter {
                    code: EQ,
                    jt: 0,
                    jf: 1,
                    k: command as u32,
                },
                op(RET, libc::SECCOMP_RET_ALLOW),
            ]);
        }
        code.push(op(RET, DENIED));
        // The final default rejects named sockets, external IPC, namespaces, ptrace,
        // permission-changing, io_uring, bpf and process-vm syscall.
        code.push(op(RET, DENIED));
        // fcntl's false branch goes directly to the default deny.
        let fcntl = code.len() - 16;
        code[fcntl].jf = 14;
        Self {
            instructions: code,
            pid_checks,
        }
    }

    /// Called only in the fork child, before exec, without allocating or locking.
    pub fn install(&mut self) -> std::io::Result<()> {
        // SAFETY: getpid has no preconditions.
        let pid = unsafe { libc::getpid() } as u32;
        for index in &self.pid_checks {
            self.instructions[*index].k = pid;
        }
        let filter = sock_fprog {
            len: self.instructions.len() as u16,
            filter: self.instructions.as_mut_ptr(),
        };
        // SAFETY: filter points at self.instructions with its length, both live
        // for the call; the kernel copies the program before returning.
        if unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, 0, &filter) }
            != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "seccomp_tests.rs"]
mod tests;
