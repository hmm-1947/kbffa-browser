use std::{env, fs, io, path::Path};

fn collect(dir: &Path, files: &mut Vec<std::path::PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), files)?;
        } else if entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut files = vec![Path::new("../index.html").to_path_buf()];
    println!("cargo:rerun-if-changed=../index.html");
    for dir in ["../public", "../src"] {
        println!("cargo:rerun-if-changed={dir}");
        collect(Path::new(dir), &mut files)?;
    }
    files.sort();
    let mut lookup = String::from("fn bundled_asset(path: &str) -> Option<&'static [u8]> { match path {\n");
    for file in files {
        let url = file.strip_prefix("../public").or_else(|_| file.strip_prefix("..")).unwrap();
        let url = url.to_string_lossy().replace('\\', "/");
        lookup.push_str(&format!("{:?} => Some(include_bytes!({:?})),\n", url, file.canonicalize()?));
    }
    lookup.push_str("_ => None, } }");
    fs::write(Path::new(&env::var_os("OUT_DIR").unwrap()).join("assets.rs"), lookup)
}
