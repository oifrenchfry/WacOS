//! Buscar (Find My): os aparelhos no iCloud.com/find, numa janela do WacOS (base.rs).
#![windows_subsystem = "windows"]

mod base;

fn main() {
    let nome = if comum::idioma::current() == comum::idioma::PT { "Buscar" } else { "Find My" };
    base::rodar(base::Site { classe: "WacOSFindMyJanela", nome, url: "https://www.icloud.com/find/" });
}
