use std::{env, fs, path::PathBuf};

fn main() {
    const DATABASE: &str = "../polymer-input-sdl3/SDL_GameControllerDB/gamecontrollerdb.txt";
    println!("cargo:rerun-if-changed={DATABASE}");
    let mut layouts = String::from("&[");
    for row in fs::read_to_string(DATABASE).unwrap().lines() {
        if !row.contains("platform:Android,") {
            continue;
        }
        let guid = row.split(',').next().unwrap();
        let mut bytes = [0u8; 16];
        for (byte, pair) in bytes.iter_mut().zip(guid.as_bytes().chunks_exact(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
        }
        if bytes[0].is_ascii_graphic() {
            let ab = row.contains(",a:b1,") && row.contains(",b:b0,");
            let xy = row.contains(",x:b3,") && row.contains(",y:b2,");
            layouts.push_str(&format!("({bytes:?}, {ab}, {xy}),"));
        }
    }
    layouts.push(']');
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("layouts.rs"),
        layouts,
    )
    .unwrap();
}
