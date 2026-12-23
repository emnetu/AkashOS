//! Builds a finished surface into the program when `AKASH_EMBED_SURFACE` names its
//! folder, so the shipped service has no files to look for.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=AKASH_EMBED_SURFACE");

    let mut files = Vec::new();
    if let Some(folder) = env::var_os("AKASH_EMBED_SURFACE").filter(|name| !name.is_empty()) {
        let folder = fs::canonicalize(folder)?;
        println!("cargo:rerun-if-changed={}", folder.display());
        collect(&folder, "", &mut files)?;
        assert!(
            files.iter().any(|(name, _)| name == "index.html"),
            "{} holds no index.html. Build the surface first.",
            folder.display()
        );
    }
    let list: String = files
        .iter()
        .map(|(name, path)| format!("({name:?}, include_bytes!({path:?})),\n"))
        .collect();
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    fs::write(out.join("surface.rs"), format!("&[{list}]"))
}

fn collect(folder: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), &format!("{name}/"), files)?;
        } else {
            files.push((name, entry.path()));
        }
    }
    files.sort();
    Ok(())
}
