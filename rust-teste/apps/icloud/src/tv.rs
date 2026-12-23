//! TV: o tv.apple.com numa janela do WacOS (base.rs), como o app TV do Mac.
#![windows_subsystem = "windows"]

mod base;

fn main() {
    base::rodar(base::Site { classe: "WacOSTVJanela", nome: "TV", url: "https://tv.apple.com/" });
}
