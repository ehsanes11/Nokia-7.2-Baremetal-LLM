fn main() {
    let path = std::env::args().nth(1).expect("DTB path");
    let bytes = std::fs::read(path).expect("read DTB");
    println!("input bytes={}", bytes.len());
    match fdt_memory_map::parse_memory_description(&bytes) {
        Ok(description) => println!(
            "accepted RAM regions={} reservations={}",
            description.ram().len(),
            description.reservations().len()
        ),
        Err(error) => println!("rejected: {error:?}"),
    }
}
