fn main() -> std::io::Result<()> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "HyprTerm")
            .set("FileDescription", "HyprTerm")
            .set("OriginalFilename", "hyprterm-windows-x64.exe")
            .compile()?;
    }
    Ok(())
}
