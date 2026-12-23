//! Numbers: o iCloud.com/numbers numa janela do WacOS (base.rs).
#![windows_subsystem = "windows"]

mod base;

fn main() {
    base::rodar(base::Site { classe: "WacOSNumbersJanela", nome: "Numbers", url: "https://www.icloud.com/numbers/" });
}
