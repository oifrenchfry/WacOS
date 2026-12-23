//! %APPDATA%\Shell\podcasts.txt: os programas seguidos, onde cada episódio parou e o que estava tocando.
//!   S  feed  título  autor  capa
//!   P  url   posição(s)  ouvido(0/1)
//!   U  url   título  programa  capa
//! Os campos vêm escapados (comum::app2d::esc). Sem Windows aqui.

use crate::dados::Programa;

/// quantos episódios começados ou ouvidos o arquivo lembra
const MAX_POSICOES: usize = 2000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posicao {
    pub url: String,
    pub segundos: u32,
    pub ouvido: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ultimo {
    pub url: String,
    pub titulo: String,
    pub programa: String,
    pub capa: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guardados {
    pub seguidos: Vec<Programa>,
    /// a mais recente no fim
    pub posicoes: Vec<Posicao>,
    pub ultimo: Option<Ultimo>,
}

impl Guardados {
    pub fn ler(linhas: &[String], separar: impl Fn(&str) -> Vec<String>) -> Guardados {
        let mut g = Guardados::default();
        for l in linhas {
            let f = separar(l);
            match f.first().map(String::as_str) {
                Some("S") if f.len() >= 5 && !f[1].is_empty() => g.seguidos.push(Programa { id: 0, feed: f[1].clone(), titulo: f[2].clone(), autor: f[3].clone(), capa: f[4].clone() }),
                Some("P") if f.len() >= 4 => g.posicoes.push(Posicao { url: f[1].clone(), segundos: f[2].parse().unwrap_or(0), ouvido: f[3] == "1" }),
                Some("U") if f.len() >= 5 => g.ultimo = Some(Ultimo { url: f[1].clone(), titulo: f[2].clone(), programa: f[3].clone(), capa: f[4].clone() }),
                _ => {}
            }
        }
        g
    }

    pub fn escrever(&self, esc: impl Fn(&str) -> String) -> Vec<String> {
        let mut v = vec!["# Podcasts do WacOS: S = seguido, P = posição, U = último".to_string()];
        v.extend(self.seguidos.iter().map(|p| format!("S\t{}\t{}\t{}\t{}", esc(&p.feed), esc(&p.titulo), esc(&p.autor), esc(&p.capa))));
        v.extend(self.posicoes.iter().map(|p| format!("P\t{}\t{}\t{}", esc(&p.url), p.segundos, p.ouvido as u8)));
        if let Some(u) = &self.ultimo {
            v.push(format!("U\t{}\t{}\t{}\t{}", esc(&u.url), esc(&u.titulo), esc(&u.programa), esc(&u.capa)));
        }
        v
    }

    pub fn segue(&self, feed: &str) -> bool {
        self.seguidos.iter().any(|p| p.feed == feed)
    }

    /// segue ou deixa de seguir
    pub fn alternar(&mut self, p: &Programa) {
        match self.seguidos.iter().position(|x| x.feed == p.feed) {
            Some(i) => {
                self.seguidos.remove(i);
            }
            None => self.seguidos.push(p.clone()),
        }
    }

    pub fn posicao(&self, url: &str) -> Option<&Posicao> {
        self.posicoes.iter().find(|p| p.url == url)
    }

    pub fn marcar(&mut self, url: &str, segundos: u32, ouvido: bool) {
        self.posicoes.retain(|p| p.url != url);
        self.posicoes.push(Posicao { url: url.to_string(), segundos, ouvido });
        if self.posicoes.len() > MAX_POSICOES {
            let sobra = self.posicoes.len() - MAX_POSICOES;
            self.posicoes.drain(..sobra);
        }
    }
}
