use oeconomicae_exporters::pdf::{
    Column, Cover, Document, Part, PdfError, Row, Style, Table, Width, render,
};

fn table(rows: usize) -> Table {
    Table {
        title: "Lista".to_string(),
        columns: vec![
            Column {
                title: "Nome".to_string(),
                width: Width::Rest,
                right: false,
            },
            Column {
                title: "Valor".to_string(),
                width: Width::Fixed(70),
                right: true,
            },
        ],
        rows: (0..rows)
            .map(|n| Row {
                cells: vec![format!("item {n}"), "1.234,56".to_string()],
                style: Style::Normal,
            })
            .collect(),
    }
}

fn document(parts: &[usize]) -> Document {
    Document {
        title: "Título".to_string(),
        footer: "rodapé".to_string(),
        cover: None,
        parts: parts
            .iter()
            .map(|rows| Part {
                title: "Parte".to_string(),
                notes: vec!["nota".to_string()],
                tables: vec![table(*rows)],
            })
            .collect(),
    }
}

fn count(bytes: &[u8], text: &[u8]) -> usize {
    bytes.windows(text.len()).filter(|w| *w == text).count()
}

/// How a text with accents is written: its bytes in hexadecimal.
fn hex(text: &str) -> Vec<u8> {
    let digits: String = text.bytes().map(|b| format!("{b:02X}")).collect();
    digits.into_bytes()
}

#[test]
fn each_part_starts_a_page() {
    let pdf = render(&document(&[2, 0, 3])).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(pdf.ends_with(b"%%EOF") || pdf.ends_with(b"%%EOF\n"));
    assert_eq!(count(&pdf, b"(Parte)"), 3);
    assert_eq!(count(&pdf, &hex("de 3")), 3);
    assert_eq!(count(&pdf, b"(1.234,56)"), 5);
}

#[test]
fn a_long_table_goes_on_in_the_next_page_with_its_titles() {
    let pdf = render(&document(&[100])).unwrap();
    let pages = count(&pdf, b"(Valor)");
    assert!(pages > 1);
    assert_eq!(count(&pdf, b"(Parte)"), 1);
    assert_eq!(count(&pdf, &hex(&format!("de {pages}"))), pages);
    assert_eq!(count(&pdf, b"(1.234,56)"), 100);
}

#[test]
fn an_empty_document_is_a_blank_page_and_an_endless_one_is_refused() {
    assert_eq!(count(&render(&document(&[])).unwrap(), &hex("de 1")), 1);
    assert_eq!(render(&document(&[0; 2001])), Err(PdfError::TooLong));
}

#[test]
fn the_cover_comes_first_without_a_footer_and_counts_as_a_page() {
    let mut with_cover = document(&[1]);
    with_cover.cover = Some(Cover {
        title: "Capa".to_string(),
        blocks: vec![("Integrantes".to_string(), vec!["Ana".to_string()])],
    });
    let pdf = render(&with_cover).unwrap();
    for text in ["(Capa)", "(Integrantes)", "(Ana)"] {
        assert_eq!(count(&pdf, text.as_bytes()), 1, "{text}");
    }
    assert_eq!(count(&pdf, &hex("1 de 2")), 0);
    assert_eq!(count(&pdf, &hex("2 de 2")), 1);
    assert_eq!(count(&pdf, &hex("rodap")), 1);
}
