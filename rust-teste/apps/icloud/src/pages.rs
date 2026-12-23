//! Pages: o iCloud.com/pages numa janela do WacOS (base.rs).
#![windows_subsystem = "windows"]

mod base;

fn main() {
    base::rodar(base::Site { classe: "WacOSPagesJanela", nome: "Pages", url: "https://www.icloud.com/pages/" });
}
