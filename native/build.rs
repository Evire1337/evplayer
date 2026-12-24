/// what Windows reads about the program before it starts it (older Windows skips what it does
/// not know)
const HEAP: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    // the shared modules of src-tauri mark their computer-only parts with `cfg(desktop)`, a
    // flag Tauri's build sets; this build is for computers only
    println!("cargo::rustc-check-cfg=cfg(desktop)");
    println!("cargo::rustc-check-cfg=cfg(mobile)");
    println!("cargo:rustc-cfg=desktop");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // a window program: no console behind it in a release build
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            println!("cargo:rustc-link-arg-bins=/SUBSYSTEM:WINDOWS");
            println!("cargo:rustc-link-arg-bins=/ENTRY:mainCRTStartup");
        }
        // the icon and the name Windows shows for the program: on the taskbar, in Explorer, on
        // shortcuts, in the Task Manager and the volume mixer
        let icon = "../src-tauri/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        let mut about = winresource::WindowsResource::new();
        about.set_icon_with_id(icon, "1").set("ProductName", "EvPlayer").set("FileDescription", "EvPlayer").set("OriginalFilename", "EvPlayer.exe");
        // Windows' newer heap: it hands freed memory back instead of keeping whole blocks of it
        // for later. A player that decodes covers and songs all day held twice what it used.
        about.set_manifest(HEAP);
        about.compile().expect("the program's icon and version");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
