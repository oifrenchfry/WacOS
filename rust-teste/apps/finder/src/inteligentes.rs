//! Pastas Inteligentes da pessoa, como no Finder: o "Salvar" da barra de busca guarda o texto e o lugar da busca na
//! barra lateral; clicar nela refaz a busca. Ficam em %APPDATA%\Arquivos\pastas-inteligentes.txt
//! ("nome<TAB>lugar<TAB>pasta<TAB>busca" por linha).

use std::path::PathBuf;

use comum::ctxmenu::Item;
use comum::windows::Win32::Foundation::POINT;
use comum::windows::Win32::UI::Shell::FOLDERID_RoamingAppData;
use comum::*;

use crate::base::*;
use crate::estado::*;
use crate::pasta::{is_dir, known_folder, navigate};

#[derive(Clone, Debug, PartialEq)]
pub struct Salva {
    pub nome: String,
    pub consulta: String,
    /// a pasta onde a busca começou (só vale com `escopo` 1)
    pub pasta: String,
    /// 0 = Este Computador, 1 = a pasta
    pub escopo: i32,
}

pub fn ler(linhas: &[String]) -> Vec<Salva> {
    linhas
        .iter()
        .filter_map(|l| {
            let mut it = l.splitn(4, '\t');
            let (nome, escopo, pasta, consulta) = (it.next()?, it.next()?, it.next()?, it.next()?);
            (!nome.is_empty() && !consulta.is_empty()).then(|| Salva { nome: nome.into(), consulta: consulta.into(), pasta: pasta.into(), escopo: (escopo == "1") as i32 })
        })
        .collect()
}

pub fn escrever(v: &[Salva]) -> Vec<String> {
    v.iter().map(|p| format!("{}\t{}\t{}\t{}", p.nome, p.escopo, p.pasta, p.consulta)).collect()
}

fn arquivo() -> PathBuf {
    let dir = PathBuf::from(known_folder(&FOLDERID_RoamingAppData)).join("Arquivos");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("pastas-inteligentes.txt")
}

static SALVAS: Global<Vec<Salva>> = Global::new(Vec::new());

/// relê do disco (outra janela pode ter salvo); chamado ao montar a barra lateral
pub fn recarregar() {
    *SALVAS.get() = if crate::modo_foto() { Vec::new() } else { ler(&app2d::read_lines(&arquivo())) };
}

pub fn todas() -> Vec<Salva> {
    SALVAS.get().clone()
}

fn gravar(v: Vec<Salva>) {
    if !crate::modo_foto() {
        app2d::write_lines(&arquivo(), &escrever(&v));
    }
    *SALVAS.get() = v;
    crate::lateral::rebuild_sidebar_from_cache();
}

/// é a busca que está na tela?
fn na_tela(p: &Salva) -> bool {
    s().searching && s().search_scope == p.escopo && s().search.string() == p.consulta && (p.escopo == 0 || same_path(&s().search_home, &p.pasta))
}

/// a pasta inteligente aberta agora (para o título e o destaque na barra lateral)
pub fn aberta() -> Option<usize> {
    if !s().searching {
        return None;
    }
    SALVAS.get().iter().position(na_tela)
}

pub fn nome_aberta() -> Option<String> {
    aberta().map(|i| SALVAS.get()[i].nome.clone())
}

/// o "Salvar" da barra de busca: pede o nome (já com o texto buscado)
pub fn pedir_nome() {
    if !s().searching || s().search.is_empty() {
        return;
    }
    let nome = s().search.string();
    crate::painel::nome_open(crate::painel::GO_SALVAR, 0, &nome);
}

/// Enter no painel do nome: `renomear` = troca o nome da `i`; senão salva a busca da tela
pub fn confirmar(nome: &str, renomear: bool, i: usize) {
    let nome = nome.trim().replace('\t', " ");
    if nome.is_empty() {
        return;
    }
    let mut v = todas();
    if renomear {
        let Some(p) = v.get_mut(i) else { return };
        p.nome = nome;
    } else {
        if !s().searching || s().search.is_empty() {
            return;
        }
        let pasta = if s().search_scope == 1 { s().search_home.clone() } else { String::new() };
        let nova = Salva { nome, consulta: s().search.string().replace('\t', " "), pasta, escopo: s().search_scope };
        match v.iter().position(na_tela) {
            Some(k) => v[k] = nova, // a mesma busca já salva: só troca o nome
            None => v.push(nova),
        }
    }
    gravar(v);
    crate::set_title();
}

pub fn abrir(i: usize) {
    let Some(p) = SALVAS.get().get(i).cloned() else { return };
    let escopo = if p.escopo == 1 && is_dir(&p.pasta) { 1 } else { 0 };
    if escopo == 1 {
        navigate(&p.pasta, true, "", false);
    } else {
        // sai da busca ou da visão atual sem listar outra pasta
        if s().searching {
            s().searching = false;
            s().folder = s().search_home.clone();
        }
        crate::listing::cancel_tag_view();
        s().tag_view = -1;
    }
    s().search.set_text(&p.consulta, false);
    crate::busca::enter_search();
    s().search_scope = escopo;
    crate::set_title();
    crate::busca::run_search();
}

/// botão direito na barra lateral
pub fn menu(i: usize, tela: POINT) {
    let Some(p) = SALVAS.get().get(i).cloned() else { return };
    let itens = [Item::new(tr("Abrir"), 1), Item::new(tr("Renomear"), 2), Item::sep(), Item::new(tr("Remover da Barra Lateral"), 3)];
    match ctxmenu::show_items(s().hwnd, tela, &itens) {
        1 => abrir(i),
        2 => crate::painel::nome_open(crate::painel::GO_RENOMEAR, i, &p.nome),
        3 => {
            let mut v = todas();
            if i < v.len() {
                v.remove(i);
                gravar(v);
            }
        }
        _ => {}
    }
    crate::invalidate();
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vai_e_volta() {
        let v = vec![
            Salva { nome: "Notas fiscais".into(), consulta: "nota .pdf".into(), pasta: "C:\\Docs".into(), escopo: 1 },
            Salva { nome: "Fotos".into(), consulta: "tipo:imagem".into(), pasta: String::new(), escopo: 0 },
        ];
        assert_eq!(ler(&escrever(&v)), v);
        assert!(ler(&["sem abas".to_string(), "x\t0\t\t".to_string()]).is_empty());
    }
}
