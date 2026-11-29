#[allow(dead_code)]
#[path = "../src/faceplate_layout.rs"]
mod faceplate_layout;
#[path = "../src/material.rs"]
mod material;
fn main() {
    let path = std::env::args().nth(1).expect("output artwork path");
    material::bake(&path);
}
