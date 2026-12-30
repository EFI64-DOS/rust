// SPDX-License-Identifier: MIT
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
thread_local! {static VALUE: std::cell::Cell<u32> = const {std::cell::Cell::new(0)};}
const LARGE: usize = 130 << 20;
static mut DATA: [u8; LARGE] = [0; LARGE];
fn main() {
    use std::io::IsTerminal;
    if std::env::args().nth(1).as_deref() == Some("child") {
        use std::io::Write;
        assert!(!std::io::stdout().is_terminal());
        std::io::stderr().write_all(&[42; 16384]).unwrap();
        println!("child");
        return;
    }
    unsafe {
        let base = std::hint::black_box((&raw mut DATA).cast::<u8>());
        base.add(LARGE - 1).write_volatile(123);
        assert_eq!(base.add(LARGE - 1).read_volatile(), 123);
    }
    println!("large image OK");
    let mut random = [0; 32];
    std::fs::File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut random)
        .unwrap();
    println!("entropy OK");
    println!("parallelism {:?}", thread::available_parallelism());
    let total = Arc::new(Mutex::new(0));
    let gate = Arc::new(Barrier::new(4));
    thread::scope(|s| {
        for i in 1..=4 {
            let total = total.clone();
            let gate = gate.clone();
            s.spawn(move || {
                VALUE.set(i);
                gate.wait();
                for _ in 0..500 {
                    *total.lock().unwrap() += VALUE.get();
                }
            });
        }
    });
    assert_eq!(*total.lock().unwrap(), 5000);
    assert_eq!(VALUE.get(), 0);
    println!("threads OK");
    use std::process::{Command, Stdio};
    let mut cat = Command::new("/bin/cat.exe")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    cat.stdin.take().unwrap().write_all(b"pipe test").unwrap();
    let echo = cat.wait_with_output().unwrap();
    assert!(echo.status.success());
    assert_eq!(echo.stdout, b"pipe test");
    let exe = std::env::current_exe().unwrap();
    println!("exe {:?}", exe);
    assert_eq!(exe.canonicalize().unwrap(), exe);
    let result = std::process::Command::new(exe)
        .arg("child")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(result.stderr, vec![42; 16384]);
    assert_eq!(result.stdout, b"child\n");
    println!("pipes OK");
    let path = "/tmp/edos-std-test";
    let f = std::fs::File::create_new(path).unwrap();
    f.set_len(8192).unwrap();
    f.set_len(13).unwrap();
    f.sync_all().unwrap();
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1700000000);
    f.set_modified(t).unwrap();
    f.lock().unwrap();
    let alias = f.try_clone().unwrap();
    drop(f);
    let other = std::fs::File::open(path).unwrap();
    assert!(matches!(
        other.try_lock_shared(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    drop(alias);
    other.try_lock().unwrap();
    other.unlock().unwrap();
    let info = other.metadata().unwrap();
    assert_eq!(info.len(), 13);
    assert_eq!(info.modified().unwrap(), t);
    drop(other);
    std::fs::remove_file(path).unwrap();
    println!("files OK");
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream, UdpSocket};
    let local = ("localhost", 0);
    let a = UdpSocket::bind(local).unwrap();
    let b = UdpSocket::bind(local).unwrap();
    b.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    a.send_to(b"ping", b.local_addr().unwrap()).unwrap();
    let mut buf = [0; 4];
    let (n, sender) = b.recv_from(&mut buf).unwrap();
    assert_eq!(sender, a.local_addr().unwrap());
    assert_eq!(&buf[..n], b"ping");
    println!("udp OK");
    let listener = TcpListener::bind(local).unwrap();
    let addr = listener.local_addr().unwrap();
    let client = thread::spawn(move || {
        let mut stream =
            TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)).unwrap();
        stream.set_nodelay(true).unwrap();
        stream.write_all(b"ping").unwrap();
        let mut reply = [0; 4];
        stream.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"pong");
    });
    let (mut server, _) = listener.accept().unwrap();
    server.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"ping");
    server.write_all(b"pong").unwrap();
    client.join().unwrap();
    println!("tcp OK");
}

#[test]
fn harness_thread() {
    assert_eq!(std::thread::spawn(|| 41 + 1).join().unwrap(), 42);
}

#[test]
fn harness_path() {
    let path = std::env::current_exe().unwrap();
    assert!(path.is_file());
    assert!(
        std::fs::symlink_metadata("/proc/self/exe")
            .unwrap()
            .is_symlink()
    );
    assert_eq!(std::fs::canonicalize("/proc/self/exe").unwrap(), path);
}

#[test]
fn mapped_file() {
    unsafe extern "C" {
        fn open(p: *const i8, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
        fn mmap(p: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
        fn munmap(p: *mut u8, n: usize) -> i32;
        fn mprotect(p: *mut u8, n: usize, prot: i32) -> i32;
        fn msync(p: *mut u8, n: usize, flags: i32) -> i32;
    }
    let name = "/tmp/std-mapped";
    let f = std::fs::File::create_new(name).unwrap();
    f.set_len(4096).unwrap();
    drop(f);
    unsafe {
        let fd = open(c"/tmp/std-mapped".as_ptr(), 2);
        assert!(fd >= 0);
        let mem = mmap(std::ptr::null_mut(), 4096, 3, 1, fd, 0);
        assert_ne!(mem.addr(), usize::MAX);
        mem.write_volatile(42);
        assert_eq!(msync(mem, 4096, 4), 0);
        assert_eq!(mprotect(mem, 4096, 1), 0);
        assert_eq!(mem.read_volatile(), 42);
        assert_eq!(munmap(mem, 4096), 0);
        assert_eq!(close(fd), 0);
    }
    assert_eq!(std::fs::read(name).unwrap()[0], 42);
    std::fs::remove_file(name).unwrap();
}

#[test]
fn tls_destructors() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    struct Local;
    impl Drop for Local {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::SeqCst);
        }
    }
    thread_local! {static LOCAL:Local=Local;}
    std::thread::spawn(|| LOCAL.with(|_| {})).join().unwrap();
    assert_eq!(DROPS.load(Ordering::SeqCst), 1);
}

#[test]
fn backtrace() {
    let trace = std::backtrace::Backtrace::force_capture();
    assert_eq!(trace.status(), std::backtrace::BacktraceStatus::Captured);
    assert!(format!("{trace:#}").lines().count() >= 2);
}

#[test]
fn record_locks() {
    #[repr(C)]
    struct Lock {
        kind: i16,
        whence: i16,
        start: i64,
        len: i64,
        pid: i32,
    }
    unsafe extern "C" {
        fn open(name: *const i8, flags: i32, ...) -> i32;
        fn close(fd: i32) -> i32;
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        fn fork() -> i32;
        fn _exit(status: i32) -> !;
        fn waitpid(pid: i32, status: *mut i32, flags: i32) -> i32;
    }
    let path = "/tmp/std-lock";
    drop(std::fs::File::create_new(path).unwrap());
    unsafe {
        let fd = open(c"/tmp/std-lock".as_ptr(), 2);
        assert!(fd >= 0);
        let mut lock = Lock {
            kind: 1,
            whence: 0,
            start: 0,
            len: 0,
            pid: 0,
        };
        assert_eq!(fcntl(fd, 8, &raw mut lock), 0);
        lock.kind = 2;
        lock.start = 16;
        lock.len = 8;
        assert_eq!(fcntl(fd, 8, &raw mut lock), 0);
        let pid = fork();
        if pid == 0 {
            lock.kind = 1;
            let acquired = fcntl(fd, 8, &raw mut lock) == 0;
            lock.start = 0;
            let blocked = fcntl(fd, 8, &raw mut lock) < 0;
            let conflict = fcntl(fd, 7, &raw mut lock) == 0 && lock.pid > 0 && lock.len == 16;
            _exit(if acquired && blocked && conflict {
                0
            } else {
                1
            });
        }
        assert!(pid > 0);
        let mut status = 0;
        assert_eq!(waitpid(pid, &mut status, 0), pid);
        assert_eq!(status, 0);
        assert_eq!(close(fd), 0);
    }
    std::fs::remove_file(path).unwrap();
}
