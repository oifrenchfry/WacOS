//! A biblioteca de gravações: as pastas (subpastas de verdade), e ao lado de cada .wav os ajustes de reprodução
//! (<nome>.ajustes) e a transcrição (<nome>.txt), que acompanham o arquivo ao renomear, mover, duplicar e apagar.

use std::path::{Path, PathBuf};

const IRMAOS: [&str; 2] = ["ajustes", "txt"];

#[derive(Clone, Copy, PartialEq)]
pub struct Ajustes {
    pub velocidade: f32,
    pub silencio: bool,
    pub realce: bool,
    pub favorita: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes { velocidade: 1.0, silencio: false, realce: false, favorita: false }
    }
}

pub fn ajustes(wav: &Path) -> Ajustes {
    let mut a = Ajustes::default();
    for l in std::fs::read_to_string(wav.with_extension("ajustes")).unwrap_or_default().lines() {
        match l.split_once('=') {
            Some(("velocidade", v)) => a.velocidade = v.parse().unwrap_or(1.0f32).clamp(0.5, 2.0),
            Some(("silencio", v)) => a.silencio = v == "1",
            Some(("realce", v)) => a.realce = v == "1",
            Some(("favorita", v)) => a.favorita = v == "1",
            _ => {}
        }
    }
    a
}

pub fn guardar_ajustes(wav: &Path, a: Ajustes) {
    let p = wav.with_extension("ajustes");
    if a == Ajustes::default() {
        let _ = std::fs::remove_file(p);
        return;
    }
    let _ = std::fs::write(p, format!("velocidade={}\nsilencio={}\nrealce={}\nfavorita={}\n", a.velocidade, a.silencio as u8, a.realce as u8, a.favorita as u8));
}

/// renomeia ou move o .wav e os irmãos
pub fn mover(de: &Path, para: &Path) -> std::io::Result<()> {
    std::fs::rename(de, para)?;
    for e in IRMAOS {
        let _ = std::fs::rename(de.with_extension(e), para.with_extension(e));
    }
    Ok(())
}

pub fn copiar(de: &Path, para: &Path) -> std::io::Result<()> {
    std::fs::copy(de, para)?;
    for e in IRMAOS {
        let _ = std::fs::copy(de.with_extension(e), para.with_extension(e));
    }
    Ok(())
}

/// o .wav e os irmãos que existem (para mandar juntos para a Lixeira)
pub fn todos(wav: &Path) -> Vec<PathBuf> {
    std::iter::once(wav.to_path_buf()).chain(IRMAOS.iter().map(|e| wav.with_extension(e))).filter(|p| p.exists()).collect()
}

/// as pastas criadas pela pessoa
pub fn pastas(raiz: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(raiz)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// os .wav da raiz e das pastas (os escondidos, começados por ".", são de trabalho)
pub fn arquivos(raiz: &Path) -> Vec<(PathBuf, String)> {
    let mut v = Vec::new();
    for pasta in std::iter::once(String::new()).chain(pastas(raiz)) {
        for e in std::fs::read_dir(raiz.join(&pasta)).into_iter().flatten().flatten() {
            let p = e.path();
            let escondido = e.file_name().to_string_lossy().starts_with('.');
            if !escondido && p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
                v.push((p, pasta.clone()));
            }
        }
    }
    v
}
