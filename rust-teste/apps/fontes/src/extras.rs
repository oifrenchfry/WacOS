//! Coleções (normais e "inteligentes"), desativar e ativar, validar e exportar.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use comum::app2d::{read_lines, write_lines};
use comum::windows::core::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::UI::Shell::*;
use comum::*;

use crate::catalogo::{self, Familia};

const COLECOES: &str = "fontes-colecoes.txt";

pub struct Colecao {
    pub nome: String,
    /// coleção inteligente: famílias cujo nome ou estilo contém isto
    pub regra: Option<String>,
    pub familias: Vec<String>,
}

impl Colecao {
    pub fn tem(&self, f: &Familia) -> bool {
        match &self.regra {
            Some(r) => {
                let r = r.to_lowercase();
                f.nome.to_lowercase().contains(&r) || f.faces.iter().any(|x| x.estilo.to_lowercase().contains(&r))
            }
            None => self.familias.contains(&f.nome),
        }
    }
}

/// uma linha por coleção: nome, "?regra" ou vazio, e as famílias, separados por TAB
pub fn ler() -> Vec<Colecao> {
    read_lines(&data_path(COLECOES))
        .iter()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let nome = p.next()?.to_string();
            if nome.is_empty() || nome.starts_with('#') {
                return None;
            }
            let regra = p.next()?.strip_prefix('?').map(str::to_string);
            Some(Colecao { nome, regra, familias: p.filter(|f| !f.is_empty()).map(str::to_string).collect() })
        })
        .collect()
}

pub fn guardar(v: &[Colecao]) {
    let linhas: Vec<String> = v
        .iter()
        .map(|c| {
            let regra = c.regra.as_ref().map(|r| format!("?{r}")).unwrap_or_default();
            std::iter::once(c.nome.clone()).chain(std::iter::once(regra)).chain(c.familias.iter().cloned()).collect::<Vec<_>>().join("\t")
        })
        .collect();
    write_lines(&data_path(COLECOES), &linhas);
}

/// problemas das fontes escolhidas: arquivo sumido ou que não abre, e o mesmo nome PostScript em dois arquivos
pub fn validar(familias: &[Familia], todas: &[Familia]) -> Vec<String> {
    let mut problemas = Vec::new();
    let mut vistos = std::collections::HashSet::new();
    let mut nomes: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for f in todas {
        for x in f.faces.iter().filter(|x| !x.postscript.is_empty()) {
            let v = nomes.entry(&x.postscript).or_default();
            if !v.iter().any(|a| a.eq_ignore_ascii_case(&x.arquivo)) {
                v.push(&x.arquivo);
            }
        }
    }
    for f in familias {
        for x in &f.faces {
            if !x.arquivo.is_empty() && vistos.insert(x.arquivo.to_lowercase()) {
                let p = Path::new(&x.arquivo);
                if !p.exists() {
                    problemas.push(format!("{}: {}", f.nome, tr("o arquivo não existe")));
                } else if !catalogo::abre(p) {
                    problemas.push(format!("{}: {}", f.nome, tr("o arquivo está danificado")));
                }
            }
            if nomes.get(x.postscript.as_str()).is_some_and(|v| v.len() > 1) {
                problemas.push(format!("{}: {} ({})", f.nome, tr("instalada em duplicata"), x.postscript));
            }
        }
    }
    problemas.sort();
    problemas.dedup();
    problemas
}

/// a janela do Windows para escolher uma pasta
pub fn escolher_pasta() -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(comum::app2d::wnd()).ok()?;
        let p: PWSTR = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// copia os arquivos das famílias; devolve (copiados, falhas). Nunca grava por cima de um arquivo diferente
pub fn exportar(familias: &[Familia], destino: &Path) -> (usize, usize) {
    let mut arquivos: Vec<&str> = familias.iter().flat_map(|f| f.faces.iter().map(|x| x.arquivo.as_str())).filter(|a| !a.is_empty()).collect();
    arquivos.sort_unstable();
    arquivos.dedup();
    let (mut ok, mut falhas) = (0, 0);
    for a in arquivos {
        let origem = Path::new(a);
        let Some(nome) = origem.file_name() else { continue };
        let para = destino.join(nome);
        let igual = para.exists() && std::fs::read(origem).ok() == std::fs::read(&para).ok();
        if igual || (!para.exists() && std::fs::copy(origem, &para).is_ok()) {
            ok += 1;
        } else {
            falhas += 1;
        }
    }
    (ok, falhas)
}
