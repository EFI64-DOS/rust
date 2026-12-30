// SPDX-License-Identifier: MIT
use super::each_addr;
use crate::ffi::CString;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut};
use crate::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, ToSocketAddrs};
use crate::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};
use crate::sys::{fs::File, unsupported};
use crate::time::{Duration, Instant};

// Keep in sync with OsInetOp in the SDK. These calls never retain buffers.
const DNS: u16 = 0;
const TCP: u16 = 1;
const LISTEN: u16 = 2;
const ACCEPT: u16 = 3;
const UDP: u16 = 4;
const CONNECT: u16 = 5;
const LOCAL: u16 = 6;
const PEER: u16 = 7;
const SEND: u16 = 8;
const SENDTO: u16 = 9;
const RECV: u16 = 10;
const PEEK: u16 = 11;
const SHUTDOWN: u16 = 12;
const TTL: u16 = 13;
const NODELAY: u16 = 14;
const BROADCAST: u16 = 15;
const KEEPALIVE: u16 = 16;
const SOCKERR: u16 = 17;

#[repr(C)]
#[derive(Default)]
struct Request {
    buffer: usize,
    length: u32,
    address: u32,
    port: u16,
    operation: u16,
    value: i32,
}
impl Request {
    fn new(operation: u16) -> Self {
        Self {
            operation,
            ..Self::default()
        }
    }
    fn target(mut self, addr: &SocketAddr) -> io::Result<Self> {
        let SocketAddr::V4(addr) = addr else {
            return unsupported();
        };
        self.address = u32::from(*addr.ip());
        self.port = addr.port();
        Ok(self)
    }
    fn addr(&self) -> SocketAddr {
        SocketAddr::from((self.address.to_be_bytes(), self.port))
    }
    fn call(&mut self, fd: i32) -> io::Result<i32> {
        unsafe extern "C" {
            fn edos_inet(fd: i32, r: *mut Request) -> i32;
        }
        let rc = unsafe { edos_inet(fd, self) };
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(rc)
        }
    }
}
pub type LookupHost = crate::option::IntoIter<SocketAddr>;
pub fn lookup_host(host: &str, port: u16) -> io::Result<LookupHost> {
    let name = CString::new(host).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut req = Request::new(DNS);
    req.buffer = name.as_ptr().expose_provenance();
    req.port = port;
    req.call(0)?;
    Ok(Some(req.addr()).into_iter())
}
#[derive(Debug)]
struct Socket {
    fd: File,
    nonblocking: AtomicBool,
    read: AtomicU64,
    write: AtomicU64,
}
impl Socket {
    fn new(fd: i32) -> Arc<Self> {
        Arc::new(Self {
            fd: File(fd),
            nonblocking: AtomicBool::new(false),
            read: AtomicU64::new(0),
            write: AtomicU64::new(0),
        })
    }
    fn open(op: u16, addr: &SocketAddr) -> io::Result<Arc<Self>> {
        Ok(Self::new(Request::new(op).target(addr)?.call(0)?))
    }
    fn wait(&self, req: &mut Request, timeout: Option<Duration>) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            match req.call(self.fd.0) {
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock && !self.nonblocking.load(Relaxed) =>
                {
                    if timeout.is_some_and(|t| start.elapsed() >= t) {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    crate::thread::sleep(Duration::from_millis(1));
                }
                rc => return rc.map(|n| n as usize),
            }
        }
    }
    fn addr(&self, op: u16) -> io::Result<SocketAddr> {
        let mut r = Request::new(op);
        r.call(self.fd.0)?;
        Ok(r.addr())
    }
    fn option(&self, op: u16, value: i32) -> io::Result<i32> {
        let mut r = Request::new(op);
        r.value = value;
        r.call(self.fd.0)
    }
    fn recv(&self, op: u16, buf: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        let mut r = Request::new(op);
        r.buffer = buf.as_mut_ptr().expose_provenance();
        r.length = buf.len().min(65535) as u32;
        let n = self.wait(&mut r, timeout(&self.read))?;
        Ok((n, r.addr()))
    }
    fn send(&self, mut r: Request, buf: &[u8]) -> io::Result<usize> {
        r.buffer = buf.as_ptr().expose_provenance();
        r.length = buf.len().min(65535) as u32;
        self.wait(&mut r, timeout(&self.write))
    }
}
fn timeout(slot: &AtomicU64) -> Option<Duration> {
    let n = slot.load(Relaxed);
    (n != 0).then(|| Duration::from_nanos(n))
}
fn set_timeout(slot: &AtomicU64, t: Option<Duration>) -> io::Result<()> {
    if t == Some(Duration::ZERO) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    slot.store(
        t.map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64),
        Relaxed,
    );
    Ok(())
}
macro_rules! socket {
    ($ty:ident) => {
        #[derive(Debug)]
        pub struct $ty(Arc<Socket>);
        impl $ty {
            pub fn socket_addr(&self) -> io::Result<SocketAddr> {
                self.0.addr(LOCAL)
            }
            pub fn duplicate(&self) -> io::Result<Self> {
                Ok(Self(self.0.clone()))
            }
            pub fn set_nonblocking(&self, b: bool) -> io::Result<()> {
                self.0.nonblocking.store(b, Relaxed);
                Ok(())
            }
            pub fn ttl(&self) -> io::Result<u32> {
                Ok(self.0.option(TTL, -1)? as u32)
            }
            pub fn set_ttl(&self, t: u32) -> io::Result<()> {
                if t > 255 {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                self.0.option(TTL, t as i32).map(drop)
            }
            pub fn set_hop_limit_v6(&self, _: u8) -> io::Result<()> {
                unsupported()
            }
            pub fn hop_limit_v6(&self) -> io::Result<u8> {
                unsupported()
            }
            pub fn take_error(&self) -> io::Result<Option<io::Error>> {
                let e = self.0.option(SOCKERR, 0)?;
                Ok((e != 0).then(|| io::Error::from_raw_os_error(e)))
            }
        }
    };
}
socket!(TcpStream);
socket!(TcpListener);
socket!(UdpSocket);
macro_rules! stream {
    ($ty:ident) => {
        impl $ty {
            pub fn peer_addr(&self) -> io::Result<SocketAddr> {
                self.0.addr(PEER)
            }
            pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
                set_timeout(&self.0.read, t)
            }
            pub fn set_write_timeout(&self, t: Option<Duration>) -> io::Result<()> {
                set_timeout(&self.0.write, t)
            }
            pub fn read_timeout(&self) -> io::Result<Option<Duration>> {
                Ok(timeout(&self.0.read))
            }
            pub fn write_timeout(&self) -> io::Result<Option<Duration>> {
                Ok(timeout(&self.0.write))
            }
            pub fn peek(&self, b: &mut [u8]) -> io::Result<usize> {
                Ok(self.0.recv(PEEK, b)?.0)
            }
        }
    };
}
stream!(TcpStream);
stream!(UdpSocket);
impl TcpStream {
    fn start(addr: &SocketAddr, t: Option<Duration>) -> io::Result<Self> {
        let s = Socket::open(TCP, addr)?;
        s.wait(&mut Request::new(CONNECT), t)?;
        Ok(Self(s))
    }
    pub fn connect<A: ToSocketAddrs>(a: A) -> io::Result<Self> {
        each_addr(a, |addr| Self::start(addr, None))
    }
    pub fn connect_timeout(a: &SocketAddr, t: Duration) -> io::Result<Self> {
        if t.is_zero() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Self::start(a, Some(t))
    }
    pub fn read(&self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        Ok(self.0.recv(RECV, b)?.0)
    }
    pub fn write(&self, b: &[u8]) -> io::Result<usize> {
        self.0.send(Request::new(SEND), b)
    }
    pub fn read_buf(&self, b: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|x| self.read(x), b)
    }
    pub fn read_vectored(&self, b: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|x| self.read(x), b)
    }
    pub fn write_vectored(&self, b: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|x| self.write(x), b)
    }
    pub fn is_read_vectored(&self) -> bool {
        false
    }
    pub fn is_write_vectored(&self) -> bool {
        false
    }
    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        self.0
            .option(
                SHUTDOWN,
                match how {
                    Shutdown::Read => 1,
                    Shutdown::Write => 2,
                    Shutdown::Both => 3,
                },
            )
            .map(drop)
    }
    pub fn set_linger(&self, _: Option<Duration>) -> io::Result<()> {
        unsupported()
    }
    pub fn linger(&self) -> io::Result<Option<Duration>> {
        unsupported()
    }
    pub fn set_nodelay(&self, b: bool) -> io::Result<()> {
        self.0.option(NODELAY, b as i32).map(drop)
    }
    pub fn nodelay(&self) -> io::Result<bool> {
        Ok(self.0.option(NODELAY, -1)? != 0)
    }
    pub fn set_keepalive(&self, b: bool) -> io::Result<()> {
        self.0.option(KEEPALIVE, b as i32).map(drop)
    }
    pub fn keepalive(&self) -> io::Result<bool> {
        Ok(self.0.option(KEEPALIVE, -1)? != 0)
    }
}
impl TcpListener {
    pub fn bind<A: ToSocketAddrs>(a: A) -> io::Result<Self> {
        each_addr(a, |addr| Socket::open(LISTEN, addr).map(Self))
    }
    pub fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        let child = TcpStream(Socket::new(
            self.0.wait(&mut Request::new(ACCEPT), None)? as i32
        ));
        let addr = child.peer_addr()?;
        Ok((child, addr))
    }
    pub fn set_only_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn only_v6(&self) -> io::Result<bool> {
        unsupported()
    }
}
impl UdpSocket {
    pub fn bind<A: ToSocketAddrs>(a: A) -> io::Result<Self> {
        each_addr(a, |addr| Socket::open(UDP, addr).map(Self))
    }
    pub fn recv_from(&self, b: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.0.recv(RECV, b)
    }
    pub fn peek_from(&self, b: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.0.recv(PEEK, b)
    }
    pub fn recv(&self, b: &mut [u8]) -> io::Result<usize> {
        Ok(self.recv_from(b)?.0)
    }
    pub fn send_to(&self, b: &[u8], a: &SocketAddr) -> io::Result<usize> {
        self.0.send(Request::new(SENDTO).target(a)?, b)
    }
    pub fn send(&self, b: &[u8]) -> io::Result<usize> {
        self.0.send(Request::new(SEND), b)
    }
    pub fn connect<A: ToSocketAddrs>(&self, a: A) -> io::Result<()> {
        each_addr(a, |addr| {
            Request::new(CONNECT)
                .target(addr)?
                .call(self.0.fd.0)
                .map(drop)
        })
    }
    pub fn set_broadcast(&self, b: bool) -> io::Result<()> {
        self.0.option(BROADCAST, b as i32).map(drop)
    }
    pub fn broadcast(&self) -> io::Result<bool> {
        Ok(self.0.option(BROADCAST, -1)? != 0)
    }
    pub fn set_multicast_loop_v4(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_loop_v4(&self) -> io::Result<bool> {
        unsupported()
    }
    pub fn set_multicast_ttl_v4(&self, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_ttl_v4(&self) -> io::Result<u32> {
        unsupported()
    }
    pub fn set_multicast_loop_v6(&self, _: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_loop_v6(&self) -> io::Result<bool> {
        unsupported()
    }
    pub fn join_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }
    pub fn leave_multicast_v4(&self, _: &Ipv4Addr, _: &Ipv4Addr) -> io::Result<()> {
        unsupported()
    }
    pub fn join_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn leave_multicast_v6(&self, _: &Ipv6Addr, _: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn set_multicast_hop_limit_v6(&self, _: u8) -> io::Result<()> {
        unsupported()
    }
    pub fn multicast_hop_limit_v6(&self) -> io::Result<u8> {
        unsupported()
    }
}
