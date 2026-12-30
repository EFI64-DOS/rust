// SPDX-License-Identifier: MIT
//! Cargo sparse index and crate downloads through the native TLS service.
use crate::util::network::http::HandleConfiguration;
type Response = http::Response<Vec<u8>>;
type Request = http::Request<Vec<u8>>;
#[derive(Clone, Debug, thiserror::Error)]
pub enum Error {
    #[error("EFI64-DOS HTTPS error: {0}")]
    Transport(String),
    #[error("unsupported request: {0}")]
    Unsupported(String),
}
unsafe extern "C" {
    fn edos_https_get(url: *const i8, body: *mut u8, capacity: usize, status: *mut i32) -> isize;
}
#[derive(Debug)]
pub struct Client(HandleConfiguration);
impl Client {
    pub fn new(config: HandleConfiguration) -> Self {
        Self(config)
    }
    pub fn bytes_pending(&self) -> u64 {
        0
    }
    pub async fn request(&self, req: Request) -> Result<Response, Error> {
        self.request_blocking(req)
    }
    pub fn request_blocking(&self, req: Request) -> Result<Response, Error> {
        if self.0.offline
            || req.method() != http::Method::GET
            || req.uri().scheme_str() != Some("https")
            || req.headers().contains_key(http::header::AUTHORIZATION)
            || !req.body().is_empty()
        {
            return Err(Error::Unsupported(
                "only public HTTPS GET requests while online are supported".into(),
            ));
        }
        let url = std::ffi::CString::new(req.uri().to_string())
            .map_err(|_| Error::Unsupported("invalid URI".into()))?;
        let mut data = Vec::<u8>::with_capacity(8 * 1024 * 1024);
        let mut status = 0;
        let n = unsafe {
            edos_https_get(
                url.as_ptr(),
                data.as_mut_ptr(),
                data.capacity(),
                &mut status,
            )
        };
        if n < 0 && !(400..600).contains(&status) {
            return Err(Error::Transport(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        if n >= 0 {
            unsafe { data.set_len(n as usize) }
        }
        data.shrink_to_fit();
        http::Response::builder()
            .status(status as u16)
            .body(data)
            .map_err(|e| Error::Transport(e.to_string()))
    }
}
