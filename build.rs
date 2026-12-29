//! Script de compilación: embebe el ícono y los metadatos de versión en el
//! ejecutable de Windows (lo que se ve en el Explorador y en *Propiedades del
//! archivo*).

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/pergamino.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/pergamino.ico");
    assert!(
        icon.exists(),
        "Falta assets/pergamino.ico. Regeneralo con: pergamino.exe --export-icon assets\\pergamino.ico"
    );

    let mut res = winresource::WindowsResource::new();
    res.set_icon(&icon.to_string_lossy());
    res.set("FileDescription", "Lector y editor de Markdown");
    res.set("ProductName", "Pergamino");
    res.set("OriginalFilename", "pergamino.exe");
    res.set("CompanyName", "Andrey Garbanzo");
    res.set("LegalCopyright", "Copyright © 2026 Andrey Garbanzo");
    res.compile()
        .expect("No se pudieron incrustar los recursos de Windows (¿falta rc.exe del Windows SDK?)");
}
