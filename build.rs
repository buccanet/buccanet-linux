//! Compiles the stylesheet and symbolic icons into a GResource bundle the binary carries.

fn main() {
    glib_build_tools::compile_resources(&["data"], "data/resources.gresource.xml", "buccanet.gresource");
}
