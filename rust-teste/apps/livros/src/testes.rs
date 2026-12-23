use std::io::{Cursor, Write};

use crate::biblioteca::*;
use crate::epub::*;

fn zip_de(arquivos: &[(&str, &str)]) -> zip::ZipArchive<Cursor<Vec<u8>>> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, t) in arquivos {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    zip::ZipArchive::new(z.finish().unwrap()).unwrap()
}

const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OPS/livro.opf"/></rootfiles></container>"#;
const OPF: &str = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>O  Livro</dc:title><dc:creator>Ana</dc:creator><dc:creator>Bia</dc:creator></metadata>
<manifest>
 <item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
 <item id="a" href="texto/um%20a.xhtml" media-type="application/xhtml+xml"/>
 <item id="b" href="texto/dois.xhtml" media-type="application/xhtml+xml"/>
 <item id="c" href="img/capa.jpg" media-type="image/jpeg" properties="cover-image"/>
</manifest>
<spine><itemref idref="a"/><itemref idref="b"/><itemref idref="x"/></spine></package>"#;
const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>
<li><a href="texto/um%20a.xhtml">Um</a><ol><li><a href="texto/um%20a.xhtml#p2">Um <em>ponto</em> dois</a></li></ol></li>
<li><a href="texto/dois.xhtml">Dois</a></li></ol></nav></body></html>"#;

#[test]
fn le_um_epub_3() {
    let mut z = zip_de(&[("META-INF/container.xml", CONTAINER), ("OPS/livro.opf", OPF), ("OPS/nav.xhtml", NAV), ("OPS/texto/um a.xhtml", "<html/>")]);
    let l = ler(&mut z).unwrap();
    assert_eq!((l.titulo.as_str(), l.autor.as_str()), ("O Livro", "Ana, Bia"));
    assert_eq!(l.capa.as_deref(), Some("OPS/img/capa.jpg"));
    assert_eq!(l.ordem, ["OPS/texto/um a.xhtml", "OPS/texto/dois.xhtml"]);
    assert_eq!(l.sumario.len(), 3);
    assert_eq!(l.sumario[1], Entrada { titulo: "Um ponto dois".into(), destino: "OPS/texto/um a.xhtml#p2".into(), nivel: 1 });
}

#[test]
fn le_o_sumario_do_epub_2_e_recusa_drm() {
    let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata/><manifest><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="a" href="a.html" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="a"/></spine></package>"#;
    let ncx = r#"<?xml version="1.0"?><!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd"><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap><navPoint id="1"><navLabel><text>Início</text></navLabel><content src="a.html"/></navPoint></navMap></ncx>"#;
    let container = CONTAINER.replace("OPS/livro.opf", "livro.opf");
    let mut z = zip_de(&[("META-INF/container.xml", &container), ("livro.opf", opf), ("toc.ncx", ncx)]);
    assert_eq!(ler(&mut z).unwrap().sumario, [Entrada { titulo: "Início".into(), destino: "a.html".into(), nivel: 0 }]);
    let cifrado = r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><EncryptedData><CipherData><CipherReference URI="a.html"/></CipherData></EncryptedData></encryption>"#;
    let mut z = zip_de(&[("META-INF/container.xml", &container), ("META-INF/encryption.xml", cifrado), ("livro.opf", opf)]);
    assert_eq!(ler(&mut z), Err(Erro::Protegido));
    assert!(!protegido(&cifrado.replace("a.html", "fonte.otf")));
    assert_eq!(ler(&mut zip_de(&[("x.txt", "oi")])), Err(Erro::Invalido));
}

#[test]
fn caminhos_nao_saem_do_livro() {
    assert_eq!(juntar("OPS/a/b.xhtml", "../img/x%20y.png"), Some("OPS/img/x y.png".into()));
    assert_eq!(juntar("OPS/b.xhtml", "#n1"), Some("OPS/b.xhtml#n1".into()));
    for ruim in ["../../x", "%2e%2e/%2e%2e/x", "a\\b", "C:/x", "https://x/y"] {
        assert_eq!(juntar("OPS/b.xhtml", ruim), None, "{ruim}");
    }
    assert!(caminho_ok("OPS/a b.xhtml"));
    for ruim in ["", "/etc", "a/../b", "a\\b", "c:", "a./b", "a "] {
        assert!(!caminho_ok(ruim), "{ruim}");
    }
    assert_eq!(codificar("a b/ç?#.html"), "a%20b/%C3%A7%3F%23.html");
    assert_eq!(decodificar(&codificar("a b/ç?#%.html")), "a b/ç?#%.html");

    let dir = std::env::temp_dir().join(format!("wacos-livro-{}", std::process::id()));
    let mut z = zip_de(&[("../fora.txt", "x"), ("dentro/a.txt", "y")]);
    extrair(&mut z, &dir.join("l")).unwrap();
    assert!(!dir.join("fora.txt").exists());
    assert_eq!(std::fs::read_to_string(dir.join("l/dentro/a.txt")).unwrap(), "y");
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(identidade("abc".as_bytes()).unwrap(), identidade("abc".as_bytes()).unwrap());
    assert!(id_ok(&identidade("abc".as_bytes()).unwrap()) && !id_ok("..") && !id_ok(""));
}

#[test]
fn guarda_a_biblioteca() {
    let mut b = Biblioteca { tema: 2, letra: 130, ..Default::default() };
    b.obras.push(Obra { id: "ab12".into(), pdf: false, titulo: "T".into(), autor: "A".into(), capa: "c.jpg".into(), capitulo: 2, fracao: 0.5, aberto: 5 });
    b.obras.push(Obra { id: "cd".into(), pdf: true, aberto: 9, ..Default::default() });
    let lida = Biblioteca::ler(&b.escrever(str::to_string), |l| l.split('\t').map(str::to_string).collect());
    assert_eq!(lida, b);
    assert_eq!(lida.em_ordem(), [1, 0]);
    assert_eq!(Biblioteca::progresso(&b.obras[0], 5), 50);
    assert_eq!(Biblioteca::progresso(&b.obras[0], 0), 0);
}
