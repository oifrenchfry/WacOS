//! Keynote: o iCloud.com/keynote numa janela do WacOS (base.rs).
#![windows_subsystem = "windows"]

mod base;

fn main() {
    base::rodar(base::Site { classe: "WacOSKeynoteJanela", nome: "Keynote", url: "https://www.icloud.com/keynote/" });
}
