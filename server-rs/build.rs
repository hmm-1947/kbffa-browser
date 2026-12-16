use flate2::{write::GzEncoder, Compression};
use std::{env, fs, io::{self, Write}, path::Path};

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
    let out_dir = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut lookup = String::from("fn bundled_asset(path: &str) -> Option<&'static [u8]> { match path {\n");
    let mut gzip_lookup = String::from("fn bundled_gzip(path: &str) -> Option<&'static [u8]> { match path {\n");
    for (index, file) in files.into_iter().enumerate() {
        let url = file.strip_prefix("../public").or_else(|_| file.strip_prefix("..")).unwrap();
        let url = url.to_string_lossy().replace('\\', "/");
        lookup.push_str(&format!("{:?} => Some(include_bytes!({:?})),\n", url, file.canonicalize()?));
        if matches!(file.extension().and_then(|ext| ext.to_str()), Some("bin" | "json" | "js" | "css" | "html" | "svg"))
            && !url.starts_with("admin/") && fs::metadata(&file)?.len() >= 1024
        {
            let bytes = fs::read(&file)?;
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(&bytes)?;
            let compressed = encoder.finish()?;
            if compressed.len() < bytes.len() {
                let gzip_file = out_dir.join(format!("asset-{index}.gz"));
                fs::write(&gzip_file, compressed)?;
                gzip_lookup.push_str(&format!("{url:?} => Some(include_bytes!({gzip_file:?})),\n"));
            }
        }
    }
    lookup.push_str("_ => None, } }");
    gzip_lookup.push_str("_ => None, } }");
    lookup.push_str(&gzip_lookup);
    fs::write(out_dir.join("assets.rs"), lookup)
}
