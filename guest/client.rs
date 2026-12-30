// SPDX-License-Identifier: MIT
//! Guest-side commands for a trusted QEMU host running serve.py.
use std::{
    env, fs,
    io::{Read, Write},
    process::{self, Command},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn transfer(
    mut data: &mut [u8],
    mut op: impl FnMut(&mut [u8]) -> std::io::Result<usize>,
) -> Result<()> {
    let mut last = Instant::now();
    let mut spins = 0;
    while !data.is_empty() {
        match op(data)? {
            0 if last.elapsed() > Duration::from_secs(60) => {
                return Err("Rust host timed out".into());
            }
            0 if spins < 32 => spins += 1,
            0 => thread::sleep(Duration::from_micros(100)),
            n => {
                last = Instant::now();
                data = &mut data[n..];
            }
        }
    }
    Ok(())
}

fn request(
    mode: u8,
    release: bool,
    manifest: Vec<u8>,
    source: Vec<u8>,
) -> Result<(String, Vec<u8>)> {
    if manifest.len() > 16384 || source.len() > 524288 {
        return Err("project exceeds bridge limit".into());
    }
    let mut port = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/rustbuild")
        .map_err(|e| format!("Rust host unavailable ({e}). Start serve.py and load rustlink.kd"))?;
    let mut req = b"ERS1".to_vec();
    req.extend([mode, release as u8]);
    req.extend((manifest.len() as u32).to_le_bytes());
    req.extend((source.len() as u32).to_le_bytes());
    req.extend(manifest);
    req.extend(source);
    transfer(&mut req, |s| port.write(s))?;
    let mut header = [0; 16];
    transfer(&mut header, |s| port.read(s))?;
    if &header[..4] != b"ERB1" {
        return Err("invalid Rust host reply".into());
    }
    let len = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()) as usize;
    let (n, d, b) = (len(4), len(8), len(12));
    if n > 64 || d > 65536 || b > 4194304 {
        return Err("oversized Rust host reply".into());
    }
    let mut reply = vec![0; n + d + b];
    for block in reply.chunks_mut(16) {
        transfer(&mut [b'+'], |s| port.write(s))?;
        transfer(block, |s| port.read(s))?;
    }
    std::io::stderr().write_all(&reply[n..n + d])?;
    if n == 0 {
        return Err("host build failed".into());
    }
    let name = std::str::from_utf8(&reply[..n])?.to_owned();
    if !valid(&name) {
        return Err("bad package name".into());
    }
    let image = reply.split_off(n + d);
    if mode != 2 && !image.starts_with(b"EDOS") {
        return Err("missing native executable".into());
    }
    Ok((name, image))
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn run() -> Result<()> {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    let cargo = cfg!(cargo_client);
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        println!(
            "EFI64-DOS Rust host bridge\n{}",
            if cargo {
                "cargo new NAME | build | check | run [--release] [-- ARGS]"
            } else {
                "rustc INPUT.rs [-O] [-o OUTPUT.exe]"
            }
        );
        return Ok(());
    }
    let cmd = args.remove(0);
    if cargo && cmd == "new" {
        if args.len() != 1 || !valid(&args[0]) {
            return Err("expected a simple package name".into());
        }
        let name = &args[0];
        fs::create_dir(name)?;
        fs::create_dir(format!("{name}/src"))?;
        fs::write(
            format!("{name}/Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        )?;
        fs::write(
            format!("{name}/src/main.rs"),
            "fn main() { println!(\"Hello, world!\"); }\n",
        )?;
        return Ok(());
    }
    if !cargo {
        let mut out = std::path::PathBuf::from(&cmd).with_extension("exe");
        let mut opt = false;
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            match flag.as_str() {
                "-O" => opt = true,
                "-o" => out = it.next().ok_or("missing output file")?.into(),
                _ => return Err(format!("unsupported option {flag}").into()),
            }
        }
        if out == std::path::Path::new(&cmd) {
            return Err("output would overwrite source".into());
        }
        let (_, image) = request(0, opt, vec![], fs::read(&cmd)?)?;
        fs::write(&out, image)?;
        println!("Built {}", out.display());
        return Ok(());
    }
    let mode = match cmd.as_str() {
        "check" => 2,
        "run" | "build" => 1,
        _ => return Err("expected new, check, build or run".into()),
    };
    let release = args.first().is_some_and(|a| a == "--release");
    if release {
        args.remove(0);
    }
    if !args.is_empty() && (cmd != "run" || args.remove(0) != "--") {
        return Err("unexpected arguments".into());
    }
    let (name, image) = request(
        mode,
        release,
        fs::read("Cargo.toml")?,
        fs::read("src/main.rs")?,
    )?;
    if mode == 2 {
        println!("Checked {name}");
        return Ok(());
    }
    let dir = if release {
        "target/release"
    } else {
        "target/debug"
    };
    fs::create_dir_all(dir)?;
    let out = format!("{dir}/{name}.exe");
    fs::write(&out, image)?;
    println!("Built {out}");
    if cmd == "run" {
        let status = Command::new(&out).args(args).status()?;
        process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Rust bridge: {e}");
        process::exit(1);
    }
}
