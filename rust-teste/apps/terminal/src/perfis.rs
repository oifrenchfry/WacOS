//! Os perfis do Terminal do macOS (Ajustes > Perfis): o fundo e o texto de cada um. As 16 cores ANSI são as mesmas.

use std::sync::atomic::{AtomicUsize, Ordering};

/// (nome, fundo, texto)
pub const PERFIS: [(&str, u32, u32); 8] = [
    ("Básico", 0x1E1E1E, 0xF2F2F2),
    ("Pro", 0x000000, 0xF2F2F2),
    ("Homebrew", 0x000000, 0x28FE14),
    ("Ocean", 0x224FBC, 0xFFFFFF),
    ("Grass", 0x13773D, 0xFFF0A5),
    ("Red Sands", 0x7A251E, 0xD7C9A7),
    ("Novel", 0xDFDBC3, 0x3B2322),
    ("Man Page", 0xFEF49C, 0x000000),
];

static ATUAL: AtomicUsize = AtomicUsize::new(0);

pub fn atual() -> usize {
    ATUAL.load(Ordering::Relaxed)
}
/// pelo nome guardado nos ajustes (um nome desconhecido fica no Básico)
pub fn usar(nome: &str) {
    ATUAL.store(PERFIS.iter().position(|p| p.0 == nome).unwrap_or(0), Ordering::Relaxed);
}
pub fn fundo() -> u32 {
    PERFIS[atual()].1
}
pub fn texto() -> u32 {
    PERFIS[atual()].2
}
