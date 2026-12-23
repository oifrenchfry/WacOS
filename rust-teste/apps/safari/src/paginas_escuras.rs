//! Modo Escuro nos sites que não têm um (o "Adaptive Dark Mode" do Safari): com o Windows no escuro, o motor escurece
//! as páginas dos sites escolhidos no menu Visualizar, ou de todos (Ajustes). Desligado por padrão. A escolha fica em
//! modo-escuro.txt, na pasta do Safari ("todos=0|1" e um site por linha).

use std::path::PathBuf;

use comum::Global;

use crate::{a, dados};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Escolha {
    pub todos: bool,
    pub sites: Vec<String>,
}

pub fn ler(txt: &str) -> Escolha {
    let mut e = Escolha::default();
    for l in txt.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match l.strip_prefix("todos=") {
            Some(v) => e.todos = v == "1",
            None => e.sites.push(l.to_string()),
        }
    }
    e
}

pub fn escrever(e: &Escolha) -> String {
    let mut t = format!("todos={}\n", e.todos as i32);
    for s in &e.sites {
        t.push_str(s);
        t.push('\n');
    }
    t
}

/// o site de um endereço da web ("www." não conta); vazio nas páginas do próprio Safari e em arquivos
pub fn site(url: &str) -> String {
    let Some(resto) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else { return String::new() };
    let host = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("").to_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

pub fn escurece(e: &Escolha, url: &str) -> bool {
    let s = site(url);
    !s.is_empty() && (e.todos || e.sites.contains(&s))
}

static ESCOLHA: Global<Option<Escolha>> = Global::new(None);

fn arquivo() -> PathBuf {
    dados::pasta().join("modo-escuro.txt")
}

pub fn escolha() -> &'static mut Escolha {
    ESCOLHA.get().get_or_insert_with(|| ler(&std::fs::read_to_string(arquivo()).unwrap_or_default()))
}

fn gravar() {
    let _ = std::fs::write(arquivo(), escrever(escolha()));
}

/// vale para a aba `id` agora (chamado a cada navegação e quando algo muda)
pub fn aplicar(id: u32) {
    let e = escolha();
    // nada escolhido: não mexe no motor
    let Some(t) = a().abas.iter().find(|t| t.id == id) else { return };
    let Some(wv) = t.wv.clone() else { return };
    let ligar = crate::escuro() && escurece(e, &t.url);
    if ligar {
        cdp(&wv, r#"{"enabled":true}"#);
        APLICADAS.get().insert(id);
    } else if APLICADAS.get().remove(&id) {
        cdp(&wv, "{}");
    }
}

static APLICADAS: Global<std::collections::BTreeSet<u32>> = Global::new(std::collections::BTreeSet::new());

/// o motor está escurecendo a aba `id`
pub fn escurecida(id: u32) -> bool {
    APLICADAS.get().contains(&id)
}

pub fn aplicar_todas() {
    let ids: Vec<u32> = a().abas.iter().map(|t| t.id).collect();
    for id in ids {
        aplicar(id);
    }
}

fn cdp(wv: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, p: &str) {
    crate::web::cdp(wv, "Emulation.setAutoDarkModeOverride", p);
}

/// o site da aba atual está na lista?
pub fn marcado() -> bool {
    let s = site(&a().cur().url);
    !s.is_empty() && escolha().sites.contains(&s)
}

/// menu Visualizar > Modo Escuro neste Site
pub fn alternar_site() {
    let s = site(&a().cur().url);
    if s.is_empty() {
        return;
    }
    let e = escolha();
    match e.sites.iter().position(|x| *x == s) {
        Some(i) => {
            e.sites.remove(i);
        }
        None => e.sites.push(s),
    }
    gravar();
    aplicar_todas();
}

/// Ajustes > Abas > Aparência
pub fn alternar_todos() {
    let e = escolha();
    e.todos = !e.todos;
    gravar();
    aplicar_todas();
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sites_e_escolhas() {
        assert_eq!(site("https://www.Exemplo.com/a?b"), "exemplo.com");
        assert_eq!(site("http://u@host:8080/x"), "host:8080");
        assert_eq!(site("file:///C:/a.html"), "");
        let e = Escolha { todos: false, sites: vec!["exemplo.com".into()] };
        assert_eq!(ler(&escrever(&e)), e);
        assert!(escurece(&e, "https://exemplo.com/") && !escurece(&e, "https://outro.com/"));
        assert!(escurece(&Escolha { todos: true, sites: vec![] }, "https://outro.com/"));
        assert!(!escurece(&Escolha { todos: true, sites: vec![] }, "about:blank"));
    }
}
