// SPDX-License-Identifier: MIT
use crate::FileTime;
use std::{fs, io, path::Path};
pub fn open(p: &Path) -> io::Result<fs::File> {
    fs::File::open(p)
}
pub fn from_last_modification_time(m: &fs::Metadata) -> FileTime {
    m.modified().unwrap_or(std::time::UNIX_EPOCH).into()
}
pub fn from_last_access_time(m: &fs::Metadata) -> FileTime {
    m.accessed().unwrap_or(std::time::UNIX_EPOCH).into()
}
pub fn from_creation_time(m: &fs::Metadata) -> Option<FileTime> {
    m.created().ok().map(Into::into)
}
pub fn set_symlink_file_times(_: &Path, _: FileTime, _: FileTime) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
