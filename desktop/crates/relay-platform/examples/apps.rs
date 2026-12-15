//! Developer check: lists displays and switchable apps, and writes the first
//! app icon to a file.
//!   cargo run -p relay-platform --example apps [out.png]

fn main() {
    let p = relay_platform::platform();
    for d in p.displays() {
        println!(
            "display {} {:?} primary={} {}x{} at {},{}",
            d.id, d.name, d.primary, d.width, d.height, d.x, d.y
        );
    }
    let apps = p.list_apps();
    for a in &apps {
        println!(
            "{}{} | {} | {}",
            if a.active { "* " } else { "  " },
            a.id,
            a.name,
            a.title
        );
    }
    if let (Some(first), Some(out)) = (apps.first(), std::env::args().nth(1)) {
        match p.app_icon(&first.id) {
            Some(png) => {
                std::fs::write(&out, &png).unwrap();
                println!("icon of {} -> {out} ({} bytes)", first.name, png.len());
            }
            None => println!("no icon for {}", first.name),
        }
    }
}
