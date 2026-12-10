use std::{env, fs, path::Path};

use sha2::{Digest, Sha256};

const OCR_MODEL_REVISION: &str = "0ab539ff43cc2e95f017103649bca7be14710dcf";

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");

    if env::var("CARGO_CFG_TARGET_OS").as_deref().ok() == Some("android") {
        let out_dir = env::var("OUT_DIR").expect("OUT_DIR is set by Cargo");
        download_model(
            &out_dir,
            "text-detection-ssfbcj81.rten",
            "text-detection.rten",
            "614aafabf27c94d386f7aa036c967c2e47e4b9938fa11531ca8f5698c1ca4c36",
        );
        download_model(
            &out_dir,
            "text-rec-checkpoint-s52qdbqt.rten",
            "text-recognition.rten",
            "606d9a0414c6b73c99df75b707c11c70d1c8b12e1d4f900922e185fc37bfca65",
        );
    }

    let config = slint_build::CompilerConfiguration::new().with_style("material".into());

    slint_build::compile_with_config("ui/main.slint", config).expect("Slint build failed");
}

fn download_model(out_dir: &str, remote_name: &str, local_name: &str, expected_sha256: &str) {
    let path = Path::new(out_dir).join(local_name);
    if let Ok(existing) = fs::read(&path) {
        if sha256(&existing) == expected_sha256 {
            return;
        }
    }

    let url = format!(
        "https://huggingface.co/robertknight/ocrs/resolve/{OCR_MODEL_REVISION}/{remote_name}"
    );
    let bytes = ureq::get(&url)
        .call()
        .unwrap_or_else(|error| panic!("Ne mogu da preuzmem OCR model {remote_name}: {error}"))
        .into_body()
        .read_to_vec()
        .unwrap_or_else(|error| panic!("Ne mogu da pročitam OCR model {remote_name}: {error}"));

    let actual_sha256 = sha256(&bytes);
    assert_eq!(
        actual_sha256, expected_sha256,
        "SHA-256 OCR modela {remote_name} se ne poklapa"
    );
    fs::write(path, bytes).expect("Ne mogu da sačuvam OCR model u Cargo OUT_DIR");
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
