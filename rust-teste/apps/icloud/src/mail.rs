//! Mail: o iCloud.com/mail numa janela do WacOS (base.rs).
#![windows_subsystem = "windows"]

mod base;

fn main() {
    base::rodar(base::Site { classe: "WacOSMailJanela", nome: "Mail", url: "https://www.icloud.com/mail/" });
}
