//! Capas de podcasts e livros nos apps: os bytes da imagem (baixados numa thread ou lidos do disco) e o bitmap do
//! Direct2D feito na hora de desenhar. O bitmap vale só para o render target que o criou: se ele mudar (janela
//! recriada, --foto), é refeito a partir dos bytes.

use std::collections::{HashMap, HashSet};

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1RenderTarget};

#[derive(Default)]
pub struct Capas {
    bytes: HashMap<String, Vec<u8>>,
    prontas: HashMap<String, (usize, Option<ID2D1Bitmap>)>,
    pedidas: HashSet<String>,
}

impl Capas {
    /// true na primeira vez que a chave é vista: quem chama busca os bytes e devolve com `guardar`
    pub fn pedir(&mut self, chave: &str) -> bool {
        !chave.is_empty() && !self.bytes.contains_key(chave) && self.pedidas.insert(chave.to_string())
    }
    /// bytes vazios = não veio (não pede de novo nesta execução)
    pub fn guardar(&mut self, chave: &str, bytes: Vec<u8>) {
        self.bytes.insert(chave.to_string(), bytes);
        self.prontas.remove(chave);
    }
    pub fn esperando(&self) -> bool {
        self.pedidas.iter().any(|k| !self.bytes.contains_key(k))
    }
    pub fn bitmap(&mut self, chave: &str, rt: &ID2D1RenderTarget) -> Option<ID2D1Bitmap> {
        let alvo = rt.as_raw() as usize;
        if let Some((de, b)) = self.prontas.get(chave) {
            if *de == alvo {
                return b.clone();
            }
        }
        let bytes = self.bytes.get(chave).filter(|b| !b.is_empty())?;
        let b = crate::app2d::load_bitmap_bytes(rt, bytes);
        self.prontas.insert(chave.to_string(), (alvo, b.clone()));
        b
    }
}
