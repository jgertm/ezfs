fn main() {
    let _ = source::open(std::path::Path::new("x"));
    let _ = las::Reader::from_path("x");
    let _ = osmpbf::ElementReader::from_path("x");
    let _ = csv::ReaderBuilder::new();
}
