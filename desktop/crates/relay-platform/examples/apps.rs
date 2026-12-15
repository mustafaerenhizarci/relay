//! Developer check: lists switchable apps and writes the first icon to a file.
//!   cargo run -p relay-platform --example apps [out.png]

fn main() {
    let p = relay_platform::platform();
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
