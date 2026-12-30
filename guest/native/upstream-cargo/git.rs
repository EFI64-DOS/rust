// SPDX-License-Identifier: MIT
// Native CLI backend inserted into Cargo's GitSource implementation.
fn materialize(&self, db: &std::path::Path) -> CargoResult<(String, std::path::PathBuf)> {
    use std::{fs,process::Command};
    use anyhow::{ensure,bail};
    let id = *self.source_id.borrow();
    let url = id.url();
    ensure!(url.scheme()=="https" && url.username().is_empty() && url.password().is_none()
        && url.query().is_none() && url.fragment().is_none(), "expected a public HTTPS Git URL");
    let mut remote=url.as_str().trim_end_matches('/').to_owned();
    if url.host_str()==Some("github.com") && !remote.ends_with(".git") {
        remote.push_str(".git");
    }
    let git=|| {
        let mut cmd=Command::new("/usr/bin/git.exe");
        for key in ["GIT_DIR","GIT_INDEX_FILE","GIT_WORK_TREE","GIT_OBJECT_DIRECTORY","GIT_COMMON_DIR"] {
            cmd.env_remove(key);
        }
        cmd.current_dir(db).args(["-c","maintenance.auto=false","-c","fetch.fsckObjects=true"]);
        cmd
    };
    let locked=id.precise_git_fragment();
    let (want, local)=match id.git_reference().unwrap() {
        GitReference::DefaultBranch=>("HEAD".to_owned(),"refs/remotes/origin/HEAD".to_owned()),
        GitReference::Branch(b)=>(format!("refs/heads/{b}"),format!("refs/remotes/origin/{b}")),
        GitReference::Tag(t)=>(format!("refs/tags/{t}"),format!("refs/tags/{t}")),
        GitReference::Rev(r)=>(r.to_owned(),format!("refs/cargo/{}",short_hash(r))),
    };
    ensure!(!want.starts_with('-') && !want.contains([':', '*','^','~',' ','\\']) && !want.is_empty(),"invalid Git reference");
    if let Some(oid)=locked {
        ensure!(oid.len()==40 && oid.bytes().all(|b|b.is_ascii_hexdigit()),"invalid locked Git object ID");
    }
    let resolve=|rev:&str| -> CargoResult<Option<String>> {
        let output=git().args(["rev-parse","--verify","--quiet","--end-of-options",&format!("{rev}^{{commit}}")]).output()?;
        if !output.status.success() { return Ok(None); }
        let oid=String::from_utf8(output.stdout)?.trim().to_owned();
        ensure!(oid.len()==40 && oid.bytes().all(|b|b.is_ascii_hexdigit()),"invalid Git object ID");
        Ok(Some(oid))
    };
    let online=self.gctx.network_allowed();
    if !db.join("HEAD").is_file() {
        ensure!(online,"Git source {url} is not cached and Cargo is offline");
        fs::create_dir_all(db)?;
        ensure!(git().args(["init","--bare","-q"]).status()?.success(),"cannot initialize Git cache");
    }
    let target=locked.unwrap_or(&local);
    let mut oid=if locked.is_some() || !online { resolve(target)? } else { None };
    if oid.is_none() {
        ensure!(online,"Git revision {target} not available offline");
        if !self.quiet { self.gctx.shell().status("Updating",format!("git repository {url}"))?; }
        let spec=match locked {
            Some(hash)=>format!("+{hash}:refs/cargo/{hash}"),
            None=>format!("+{want}:{local}"),
        };
        ensure!(git().args(["fetch","--no-tags","--no-recurse-submodules","--",&remote,&spec]).status()?.success(),"Git fetch failed for {url}");
        oid=resolve(target)?;
    }
    let Some(oid)=oid else { bail!("Git revision {target} did not resolve to a commit"); };
    let dir=self.gctx.git_checkouts_path().join(&self.ident).join(&oid).into_path_unlocked();
    let marker=dir.join(".cargo-ok");
    if fs::read_to_string(&marker).ok().as_ref()!=Some(&oid) {
        if dir.exists() {fs::remove_dir_all(&dir)?;}
        fs::create_dir_all(&dir)?;
        let index=db.join("checkout-index");
        let _=fs::remove_file(&index);
        ensure!(git().env("GIT_INDEX_FILE",&index).arg(format!("--work-tree={}",dir.display()))
            .args(["checkout","-f",&oid,"--","."]).status()?.success(),"Git checkout failed");
        if dir.join(".gitmodules").exists() { bail!("Git submodules are not supported on EFI64-DOS"); }
        fs::write(marker,&oid)?;
    }
    Ok((oid,dir))
}
