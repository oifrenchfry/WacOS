//! Build de diagnóstico (não vai para o main): quanto da thread da interface cada coisa gasta. A cada 30 s uma linha
//! "medidor:" por item no shell.log, em % de um núcleo.
use std::cell::RefCell;
use std::collections::HashMap;

#[link(name = "kernel32")]
extern "system" {
    fn QueryThreadCycleTime(thread: isize, ciclos: *mut u64) -> i32;
}

fn ciclos() -> u64 {
    let mut c = 0;
    unsafe {
        QueryThreadCycleTime(-2, &mut c); // -2: a própria thread
    }
    c
}

fn relogio() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

#[derive(Default)]
struct Conta {
    itens: HashMap<String, (u64, u32)>,
    desde: (u64, u64),
}

thread_local!(static CONTA: RefCell<Conta> = RefCell::new(Conta::default()));

pub struct Medida(String, u64);

/// conta os ciclos desta thread até o fim do escopo
pub fn m(nome: impl Into<String>) -> Medida {
    Medida(nome.into(), ciclos())
}

impl Drop for Medida {
    fn drop(&mut self) {
        soma(std::mem::take(&mut self.0), ciclos().saturating_sub(self.1));
    }
}

fn soma(nome: String, c: u64) {
    CONTA.with(|x| {
        let mut x = x.borrow_mut();
        let e = x.itens.entry(nome).or_default();
        e.0 += c;
        e.1 += 1;
    });
}

pub fn evento(nome: String) {
    soma(nome, 0);
}

/// chamada pelo laço de mensagens: a cada 30 s grava e zera
pub fn talvez_gravar() {
    let (agora, c) = (relogio(), ciclos());
    let pronto = CONTA.with(|x| {
        let mut x = x.borrow_mut();
        if x.desde.0 == 0 {
            x.desde = (agora, c);
        }
        // o TSC destes processadores anda entre 2 e 4 GHz: ~30 s
        if agora - x.desde.0 < 80_000_000_000 {
            return None;
        }
        let v = std::mem::take(&mut x.itens);
        let d = x.desde;
        x.desde = (agora, c);
        Some((v, d))
    });
    let Some((v, (t0, c0))) = pronto else { return };
    let total = (agora - t0) as f64;
    let mut v: Vec<_> = v.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(b.1 .1.cmp(&a.1 .1)));
    crate::log!("medidor: ===== thread da interface {:.1}% de um núcleo", (c - c0) as f64 * 100.0 / total);
    for (nome, (cic, n)) in v.into_iter().take(30) {
        crate::log!("medidor: {:5.1}% {n:6}x {nome}", cic as f64 * 100.0 / total);
    }
}
