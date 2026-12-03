//! Incrusta en el ejecutable de Windows el icono, la información de versión
//! y el manifiesto. En los demás sistemas no hace nada.

/// Manifiesto de la aplicación:
/// - `asInvoker`: arranca sin pedir elevación; quien quiera administrador
///   lo pide desde dentro con la tecla `a`.
/// - `activeCodePage` UTF-8: las API de Windows terminadas en «A» y la
///   biblioteca de C trabajan en UTF-8, como el resto del programa.
/// - `supportedOS`: sin declararlo, Windows le contaría al programa que se
///   ejecuta en una versión antigua.
const MANIFIESTO: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Jomar.JomarDiag" version="1.0.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>
"#;

/// Identificador de idioma de los recursos: español (España).
const IDIOMA: u16 = 0x0C0A;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/jomar.ico");
    // Se mira el sistema de destino, no el de compilación.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut recursos = winresource::WindowsResource::new();
    recursos
        .set_icon("assets/jomar.ico")
        .set_language(IDIOMA)
        .set_manifest(MANIFIESTO)
        .set("CompanyName", "Jomar")
        .set("ProductName", "jomar-diag")
        .set("FileDescription", env!("CARGO_PKG_DESCRIPTION"))
        .set("InternalName", "jomar-diag")
        .set("OriginalFilename", "jomar-diag.exe")
        .set("LegalCopyright", "Jomar");
    // La versión del fichero y del producto salen de la del Cargo.toml.
    if let Err(error) = recursos.compile() {
        // Sin recursos el programa funciona igual; avisar basta, pero que
        // se vea: un exe sin icono ni manifiesto no debe publicarse.
        println!("cargo:warning=no se han podido incrustar los recursos de Windows: {error}");
        std::process::exit(1);
    }
}
