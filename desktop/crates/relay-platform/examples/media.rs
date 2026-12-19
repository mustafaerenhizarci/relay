//! Prints now playing and the mixer: `cargo run -p relay-platform --example media`
fn main() {
    let p = relay_platform::platform();
    for _ in 0..3 {
        if let Some(np) = p.now_playing() {
            println!(
                "{} — {} [{}] {}/{}s playing={} art={}B",
                np.title,
                np.artist,
                np.app_name,
                np.elapsed_secs as u32,
                np.duration_secs as u32,
                np.playing,
                np.artwork.as_ref().map_or(0, |a| a.len())
            );
        } else {
            println!("nothing playing (yet)");
        }
        println!("{:?}", p.mixer());
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
}
