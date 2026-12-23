use std::fmt::Write as _;
use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;

const CATALOG: usize = 1;
const PAGES: usize = 2;
const RESOURCES: usize = 3;
const INFO: usize = 4;
const RESERVED: usize = 4;
const BYTE_ORDER_MARK: u16 = 0xFEFF;

pub(super) struct File {
    width: f32,
    height: f32,
    objects: Vec<Vec<u8>>,
    forms: Vec<usize>,
    pages: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Form(usize);

fn compressed(content: &str) -> std::io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(content.as_bytes())?;
    encoder.finish()
}

pub(super) fn draw(content: &mut String, numbers: &[f32], operator: &str) {
    for number in numbers {
        let _ = write!(content, "{number:.4} ");
    }
    let _ = writeln!(content, "{operator}");
}

fn stream(entries: &str, content: &str) -> std::io::Result<Vec<u8>> {
    let data = compressed(content)?;
    let mut object = format!("<<{entries}/Filter/FlateDecode/Length {}>>", data.len()).into_bytes();
    object.extend(b"\nstream\n");
    object.extend(data);
    object.extend(b"\nendstream");
    Ok(object)
}

fn written_text(text: &str) -> String {
    let mut hex = String::from("<");
    for unit in std::iter::once(BYTE_ORDER_MARK).chain(text.encode_utf16()) {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

impl File {
    pub(super) fn new(width: f32, height: f32) -> File {
        File {
            width,
            height,
            objects: Vec::new(),
            forms: Vec::new(),
            pages: Vec::new(),
        }
    }

    fn add(&mut self, object: Vec<u8>) -> usize {
        self.objects.push(object);
        RESERVED + self.objects.len()
    }

    pub(super) fn form(&mut self, bounds: [f32; 4], content: &str) -> std::io::Result<Form> {
        let [left, top, right, bottom] = bounds;
        let edges = format!("[{left:.2} {top:.2} {right:.2} {bottom:.2}]");
        let entries = format!("/Type/XObject/Subtype/Form/BBox{edges}/Resources<<>>");
        let object = self.add(stream(&entries, content)?);
        self.forms.push(object);
        Ok(Form(self.forms.len() - 1))
    }

    pub(super) fn page(&mut self, content: &str) -> std::io::Result<()> {
        let mut turned = String::new();
        draw(&mut turned, &[1., 0., 0., -1., 0., self.height], "cm");
        turned.push_str(content);
        let content = self.add(stream("", &turned)?);
        let page = format!(
            "<</Type/Page/Parent {PAGES} 0 R/MediaBox[0 0 {:.2} {:.2}]\
             /Resources {RESOURCES} 0 R/Contents {content} 0 R>>",
            self.width, self.height
        );
        let page = self.add(page.into_bytes());
        self.pages.push(page);
        Ok(())
    }

    pub(super) fn finish(self, title: &str) -> Vec<u8> {
        let kids: String = self
            .pages
            .iter()
            .map(|page| format!("{page} 0 R "))
            .collect();
        let forms: String = self
            .forms
            .iter()
            .enumerate()
            .map(|(index, object)| format!("/F{index} {object} 0 R"))
            .collect();
        let head = [
            format!("<</Type/Catalog/Pages {PAGES} 0 R>>"),
            format!("<</Type/Pages/Count {}/Kids[{kids}]>>", self.pages.len()),
            format!("<</XObject<<{forms}>>>>"),
            format!("<</Title {}/Producer(KChess)>>", written_text(title)),
        ];
        let mut file = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut places = Vec::new();
        let objects = head.into_iter().map(String::into_bytes).chain(self.objects);
        for (index, object) in objects.enumerate() {
            places.push(file.len());
            file.extend((index + 1).to_string().into_bytes());
            file.extend(b" 0 obj\n");
            file.extend(object);
            file.extend(b"\nendobj\n");
        }
        let table = file.len();
        let count = places.len() + 1;
        file.extend(b"xref\n0 ");
        file.extend(count.to_string().into_bytes());
        file.extend(b"\n0000000000 65535 f \n");
        for place in places {
            file.extend(format!("{place:010} 00000 n \n").into_bytes());
        }
        file.extend(b"trailer\n");
        file.extend(format!("<</Size {count}/Root {CATALOG} 0 R/Info {INFO} 0 R>>").into_bytes());
        file.extend(b"\nstartxref\n");
        file.extend(table.to_string().into_bytes());
        file.extend(b"\n%%EOF\n");
        file
    }
}

impl Form {
    pub(super) fn at(self, x: f32, y: f32, scale: f32) -> String {
        let mut content = String::new();
        draw(&mut content, &[], "q");
        draw(&mut content, &[scale, 0., 0., scale, x, y], "cm");
        // gpui-lints: allow(literal_text) the PDF operator that draws a form
        let _ = writeln!(content, "/F{} Do", self.0);
        draw(&mut content, &[], "Q");
        content
    }
}

#[cfg(test)]
mod tests {
    use super::File;

    #[test]
    fn every_object_is_where_the_table_says() {
        let mut file = File::new(100., 200.);
        let form = file.form([0., 0., 10., 10.], "0 0 m 10 10 l S").unwrap();
        file.page(&form.at(5., 6., 2.)).unwrap();
        let bytes = file.finish("Ruy López");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Title <FEFF005200750079"));
        let find = |what: &[u8]| {
            bytes
                .windows(what.len())
                .rposition(|part| part == what)
                .unwrap()
        };
        let after = |at: usize| {
            std::str::from_utf8(&bytes[at..])
                .unwrap()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let table: usize = after(find(b"startxref"))[1].parse().unwrap();
        let rows = after(table);
        assert_eq!(rows[0], "xref");
        for (index, row) in rows[3..]
            .iter()
            .take_while(|row| row.ends_with("n "))
            .enumerate()
        {
            let place: usize = row[..10].parse().unwrap();
            let named = format!("{} 0 obj", index + 1);
            assert!(bytes[place..].starts_with(named.as_bytes()), "{named}");
        }
    }
}
