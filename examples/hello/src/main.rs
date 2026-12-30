// SPDX-License-Identifier: MIT
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read, Seek, SeekFrom},
    time::{Duration, Instant, SystemTime},
};

fn main() -> io::Result<()> {
    println!(
        "Hello from Rust on {}! {:?}",
        env::consts::OS,
        env::args().collect::<Vec<_>>()
    );
    assert_eq!(size_of::<std::ffi::c_long>(), 4);
    let start = Instant::now();
    let dir = env::temp_dir().join(format!("rust-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("demo.txt");
    fs::write(&path, "Hello, EFI64-DOS!")?;
    let mut f = fs::File::open(&path)?;
    assert_eq!(f.metadata()?.len(), 17);
    f.seek(SeekFrom::Start(7))?;
    let mut text = String::new();
    f.read_to_string(&mut text)?;
    assert_eq!(text, "EFI64-DOS!");
    drop(f);
    let mut files = HashMap::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        files.insert(entry.file_name(), entry.metadata()?.len());
    }
    assert_eq!(files.len(), 1);
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    println!("File I/O passed in {}", env::current_dir()?.display());
    std::thread::sleep(Duration::from_millis(20));
    assert!(start.elapsed() >= Duration::from_millis(20));
    println!("Rust PASS, UTC {:?}", SystemTime::now());
    Ok(())
}
