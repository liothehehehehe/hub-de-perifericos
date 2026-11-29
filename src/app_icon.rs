pub fn load() -> image::RgbaImage {
    image::load_from_memory_with_format(
        include_bytes!("../assets/hub-icon.png"),
        image::ImageFormat::Png,
    )
    .expect("the bundled hub icon must be a PNG")
    .into_rgba8()
}
