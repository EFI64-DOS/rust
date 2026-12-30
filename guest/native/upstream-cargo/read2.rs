// SPDX-License-Identifier: MIT
use std::{
    io::{self, Read},
    process::{ChildStderr, ChildStdout},
};
pub fn read2(
    out: ChildStdout,
    err: ChildStderr,
    data: &mut dyn FnMut(bool, &mut Vec<u8>, bool),
) -> io::Result<()> {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    let pump = move |mut f: Box<dyn Read + Send>, stdout| {
        let mut buf = [0; 4096];
        loop {
            let n = match f.read(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            if tx.send(Ok((stdout, buf[..n].to_vec()))).is_err() || n == 0 {
                break;
            }
        }
    };
    let copy = pump.clone();
    let a = std::thread::spawn(move || copy(Box::new(out), true));
    let b = std::thread::spawn(move || pump(Box::new(err), false));
    let mut pending = [vec![], vec![]];
    for r in rx {
        let (stdout, chunk) = r?;
        let bytes = &mut pending[stdout as usize];
        bytes.extend_from_slice(&chunk);
        data(stdout, bytes, chunk.is_empty());
    }
    a.join().unwrap();
    b.join().unwrap();
    Ok(())
}
