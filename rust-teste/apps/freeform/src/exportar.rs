//! O quadro como imagem PNG: tudo o que está nele, com uma margem, em 2 pixels por ponto.

use std::path::Path;

use comum::app2d::{self, *};
use comum::windows::core::{Interface, Result};
use comum::windows::Win32::Foundation::E_FAIL;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use comum::*;

use crate::desenho::{self, Imagens};
use crate::quadro::Quadro;

const MARGEM: f32 = 32.0;
const MAX_LADO: f32 = 8000.0;

pub fn png(q: &Quadro, pasta: &Path, destino: &str) -> Result<()> {
    let c = q.caixa().ok_or_else(|| comum::windows::core::Error::from(E_FAIL))?;
    let (l, a) = (c.2 - c.0 + 2.0 * MARGEM, c.3 - c.1 + 2.0 * MARGEM);
    let escala = 2.0f32.min(MAX_LADO / l.max(a));
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = wic.CreateBitmap((l * escala).ceil() as u32, (a * escala).ceil() as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let alvo = d2d().CreateWicBitmapRenderTarget(&bmp, &props)?;
        let pincel = alvo.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None)?;
        // o desenho dos itens usa o render target "atual": troca e devolve
        let (rt_antes, br_antes) = (app2d::s().rt.replace(alvo.cast()?), app2d::s().br.replace(pincel));
        alvo.BeginDraw();
        alvo.Clear(Some(&rgb(255, 255, 255, 1.0)));
        desenho::transformar(escala, (MARGEM - c.0) * escala, (MARGEM - c.1) * escala);
        let mut imagens = Imagens::default();
        for i in &q.itens {
            desenho::item(i, pasta, &mut imagens, false, false);
        }
        let fim = alvo.EndDraw(None, None);
        app2d::s().rt = rt_antes;
        app2d::s().br = br_antes;
        fim?;
        salvar_png(&bmp, destino)
    }
}
