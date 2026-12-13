use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for size in sizes {
        let png = fs::read(format!("assets/spark-{size}.png")).unwrap();
        let offset = (6 + 16 * sizes.len() + data.len()) as u32;
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        data.extend(png);
    }
    ico.extend(data);
    let file = out.join("nexora.ico");
    fs::write(&file, ico).unwrap();
    let mut res = winresource::WindowsResource::new();
    res.set_manifest(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
</assembly>"#,
    );
    res.set_icon(file.to_str().unwrap())
        .set("ProductName", "Nexora Assist")
        .set("FileDescription", "Nexora Assist");
    if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        let rc = out.join("nexora.rc");
        let obj = out.join("nexora.o");
        res.write_resource_file(&rc).unwrap();
        assert!(std::process::Command::new("windres")
            .arg(rc)
            .arg(&obj)
            .status()
            .unwrap()
            .success());
        println!("cargo:rustc-link-arg={}", obj.display());
        return;
    }
    res.compile().unwrap();
}
