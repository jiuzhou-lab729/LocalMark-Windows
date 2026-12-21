// GPUI's Windows backend already embeds the PerMonitorV2 manifest.
fn main() {
    let target = std::env::var("TARGET").unwrap();
    assert!(
        target.starts_with("x86_64-pc-windows-"),
        "LocalMark requires Windows x64"
    );
}
