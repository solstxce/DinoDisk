use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

const MAGIC: &[u8; 8] = b"DINOPKG1";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("Usage: pack <stub-exe> <stage-dir> <output-setup-exe>");
        std::process::exit(1);
    }

    let stub_path = PathBuf::from(&args[1]);
    let stage_dir = PathBuf::from(&args[2]);
    let out_path = PathBuf::from(&args[3]);

    // 1. Compress stage_dir into tar + zstd (level 15 = small & blazing fast decompression)
    let mut zstd_buf: Vec<u8> = Vec::new();
    {
        let mut encoder = zstd::stream::write::Encoder::new(&mut zstd_buf, 15)
            .expect("failed to create zstd encoder");
        {
            let mut tar = tar::Builder::new(&mut encoder);
            tar.append_dir_all(".", &stage_dir)
                .expect("failed to pack stage directory into tar");
            tar.finish().expect("failed to finish tar");
        }
        encoder.finish().expect("failed to finish zstd stream");
    }

    let sha = Sha256::digest(&zstd_buf);
    let stub_bytes = fs::read(&stub_path).expect("failed to read setup stub exe");

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).expect("failed to create output dir");
    }

    let mut out = File::create(&out_path).expect("failed to create output setup exe");
    out.write_all(&stub_bytes).expect("write stub failed");
    out.write_all(&zstd_buf).expect("write payload failed");
    out.write_all(&(zstd_buf.len() as u64).to_le_bytes())
        .expect("write length failed");
    out.write_all(sha.as_slice()).expect("write sha256 failed");
    out.write_all(MAGIC).expect("write magic failed");
    out.flush().expect("flush failed");

    println!(
        "Packed {} ({:.2} MiB total: stub {:.2} MiB + zstd payload {:.2} MiB, sha256: {:x})",
        out_path.display(),
        (stub_bytes.len() + zstd_buf.len() + 48) as f64 / (1024.0 * 1024.0),
        stub_bytes.len() as f64 / (1024.0 * 1024.0),
        zstd_buf.len() as f64 / (1024.0 * 1024.0),
        sha
    );
}
