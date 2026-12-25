//! Writes documents for Word and workbooks for Excel: XML files in a ZIP archive.

/// CRC-32 as ZIP wants it.
fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |mut c, b| {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        c
    })
}

/// ZIP archive whose files are stored without compression. The date is always 1980-01-01, so equal contents give equal files.
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        // what both headers have in common: version, flags (names are UTF-8), method, time, date, checksum, sizes, length of the name, no extra field
        let mut head = Vec::new();
        for v in [20u16, 0x0800, 0, 0, 0x0021] {
            head.extend(v.to_le_bytes());
        }
        for v in [crc32(data), data.len() as u32, data.len() as u32] {
            head.extend(v.to_le_bytes());
        }
        for v in [name.len() as u16, 0] {
            head.extend(v.to_le_bytes());
        }
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(data);
        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(&head);
        // no comment, disk 0, no attributes
        index.extend([0u8; 10]);
        index.extend(at.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

pub fn escape(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).fold(String::new(), |mut out, c| {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            c => out.push(c),
        }
        out
    })
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

fn relations(list: &[(&str, &str, &str)]) -> Vec<u8> {
    let lines: String = list.iter().map(|(id, kind, target)| format!("<Relationship Id=\"{id}\" Type=\"{RELATIONS}/{kind}\" Target=\"{target}\"/>")).collect();
    format!("{XML}<Relationships xmlns=\"{PACKAGE}/relationships\">{lines}</Relationships>").into_bytes()
}

fn content_types(list: &[(&str, &str)]) -> Vec<u8> {
    let lines: String =
        list.iter().map(|(part, kind)| format!("<Override PartName=\"{part}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>")).collect();
    format!(
        "{XML}<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/>{lines}</Types>"
    )
    .into_bytes()
}

/// Cell of a workbook.
pub enum Cell {
    Text(String),
    Count(usize),
    /// Shown with three decimals.
    Number(f64),
    /// Formula and its value, shown with three decimals.
    Formula(String, f64),
}

/// Sheet with a title, lines about the whole, and a table with a last line for its sums.
pub struct Sheet {
    pub name: String,
    pub title: String,
    pub about: Vec<(String, String)>,
    /// Headings with the widths of their columns, in characters.
    pub head: Vec<(String, f64)>,
    pub rows: Vec<Vec<Cell>>,
    pub sums: Vec<Cell>,
}

impl Sheet {
    /// Number of the line in Excel where the table starts below its headings.
    pub fn first(&self) -> usize {
        self.about.len() + 4
    }
}

/// Name of a column: A, B, … (no more than 26 are needed).
pub fn column(i: usize) -> char {
    (b'A' + i as u8) as char
}

pub fn workbook(s: &Sheet) -> Vec<u8> {
    let cell = |line: usize, i: usize, c: &Cell, styles: [usize; 3]| {
        let at = format!("{}{line}", column(i));
        match c {
            Cell::Text(t) => format!("<c r=\"{at}\" s=\"{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", styles[0], escape(t)),
            Cell::Count(n) => format!("<c r=\"{at}\" s=\"{}\"><v>{n}</v></c>", styles[1]),
            Cell::Number(v) => format!("<c r=\"{at}\" s=\"{}\"><v>{v}</v></c>", styles[2]),
            Cell::Formula(f, v) => format!("<c r=\"{at}\" s=\"{}\"><f>{}</f><v>{v}</v></c>", styles[2], escape(f)),
        }
    };
    let text = |t: &str| Cell::Text(t.into());
    let mut rows = format!("<row r=\"1\" ht=\"26\" customHeight=\"1\">{}</row>", cell(1, 0, &text(&s.title), [1; 3]));
    for (i, (name, value)) in s.about.iter().enumerate() {
        rows += &format!("<row r=\"{0}\">{1}{2}</row>", i + 2, cell(i + 2, 0, &text(name), [7; 3]), cell(i + 2, 2, &text(value), [0; 3]));
    }
    let head = s.first() - 1;
    let line = |n: usize, cells: &[Cell], styles: [usize; 3]| {
        format!("<row r=\"{n}\">{}</row>", cells.iter().enumerate().map(|(i, c)| cell(n, i, c, styles)).collect::<String>())
    };
    rows += &line(head, &s.head.iter().map(|h| text(&h.0)).collect::<Vec<_>>(), [2; 3]);
    for (i, r) in s.rows.iter().enumerate() {
        rows += &line(s.first() + i, r, [3, 4, 5]);
    }
    let last = s.first() + s.rows.len();
    rows += &line(last, &s.sums, [6, 8, 9]);
    let widths: String = s.head.iter().enumerate().map(|(i, h)| format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", i + 1, h.1)).collect();
    let end = column(s.head.len() - 1);
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let sheet = format!(
        "{XML}<worksheet xmlns=\"{main}\"><sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr><dimension ref=\"A1:{end}{last}\"/>\
         <sheetViews><sheetView workbookViewId=\"0\" showGridLines=\"0\"><pane ySplit=\"{head}\" topLeftCell=\"A{0}\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>\
         <sheetFormatPr defaultRowHeight=\"16.5\"/><cols>{widths}</cols><sheetData>{rows}</sheetData><autoFilter ref=\"A{head}:{end}{1}\"/>\
         <pageMargins left=\"0.4\" right=\"0.4\" top=\"0.5\" bottom=\"0.5\" header=\"0.3\" footer=\"0.3\"/>\
         <pageSetup paperSize=\"9\" orientation=\"landscape\" fitToWidth=\"1\" fitToHeight=\"0\"/></worksheet>",
        s.first(),
        last - 1
    );
    let font = |extra: &str, size: f64| format!("<font>{extra}<sz val=\"{size}\"/><name val=\"Microsoft JhengHei\"/><family val=\"2\"/></font>");
    let side = |s: &str| format!("<{s} style=\"thin\"><color rgb=\"FFBFC7D1\"/></{s}>");
    let border: String = ["left", "right", "top", "bottom"].iter().map(|s| side(s)).collect();
    // number format, font, fill, border and alignment of the styles 0 to 9
    let styles: String = [
        (0, 0, 0, 0, "left"),
        (0, 1, 0, 0, "left"),
        (0, 2, 2, 1, "center"),
        (0, 0, 0, 1, "left"),
        (0, 0, 0, 1, "right"),
        (164, 0, 0, 1, "right"),
        (0, 3, 3, 1, "left"),
        (0, 3, 0, 0, "left"),
        (0, 3, 3, 1, "right"),
        (164, 3, 3, 1, "right"),
    ]
    .iter()
    .map(|(n, f, l, b, a)| {
        format!("<xf numFmtId=\"{n}\" fontId=\"{f}\" fillId=\"{l}\" borderId=\"{b}\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\"><alignment horizontal=\"{a}\" vertical=\"center\"/></xf>")
    })
    .collect();
    let style = format!(
        "{XML}<styleSheet xmlns=\"{main}\"><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"0.000\"/></numFmts>\
         <fonts count=\"4\">{}{}{}{}</fonts><fills count=\"4\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>\
         <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF1F5FA8\"/></patternFill></fill><fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFE4EFFC\"/></patternFill></fill></fills>\
         <borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border><border>{border}<diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"10\">{styles}</cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
        font("", 10.0),
        font("<b/>", 16.0),
        font("<b/><color rgb=\"FFFFFFFF\"/>", 10.0).replace("<b/><color rgb=\"FFFFFFFF\"/><sz val=\"10\"/>", "<b/><sz val=\"10\"/><color rgb=\"FFFFFFFF\"/>"),
        font("<b/>", 10.0),
    );
    let name = escape(&s.name);
    let book = format!(
        "{XML}<workbook xmlns=\"{main}\" xmlns:r=\"{RELATIONS}\"><sheets><sheet name=\"{name}\" sheetId=\"1\" r:id=\"rId1\"/></sheets>\
         <definedNames><definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"0\" hidden=\"1\">'{name}'!$A${head}:${end}${0}</definedName>\
         <definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">'{name}'!${head}:${head}</definedName></definedNames></workbook>",
        last - 1
    );
    zip(&[
        ("[Content_Types].xml", content_types(&[("/xl/workbook.xml", "spreadsheetml.sheet.main"), ("/xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"), ("/xl/styles.xml", "spreadsheetml.styles")])),
        ("_rels/.rels", relations(&[("rId1", "officeDocument", "xl/workbook.xml")])),
        ("xl/workbook.xml", book.into_bytes()),
        ("xl/_rels/workbook.xml.rels", relations(&[("rId1", "worksheet", "worksheets/sheet1.xml"), ("rId2", "styles", "styles.xml")])),
        ("xl/worksheets/sheet1.xml", sheet.into_bytes()),
        ("xl/styles.xml", style.into_bytes()),
    ])
}

/// Colour of the text in a cell of a table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Strong,
    Good,
    Bad,
}

/// What a document consists of.
#[derive(Clone, Debug)]
pub enum Block {
    Title(String),
    Heading(String),
    Text(String),
    Bullet(String),
    /// PNG file with its size in pixels; as wide as the page.
    Picture(Vec<u8>, (usize, usize)),
    /// Shares of the width, headings (may be missing), and rows.
    Table { widths: Vec<u32>, head: Vec<String>, rows: Vec<Vec<(String, Tone)>> },
}

/// Width of the text on a page of A4 with margins of 20 mm, in twentieths of a point.
const PAGE: u32 = 9638;

pub fn document(blocks: &[Block], footer: &str) -> Vec<u8> {
    let run = |t: &str, props: &str| {
        let props = if props.is_empty() { String::new() } else { format!("<w:rPr>{props}</w:rPr>") };
        format!("<w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r>", escape(t))
    };
    let styled = |style: &str, t: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{}</w:p>", run(t, ""));
    let (mut body, mut pictures): (String, Vec<Vec<u8>>) = Default::default();
    for b in blocks {
        match b {
            Block::Title(t) => body += &styled("Title", t),
            Block::Heading(t) => body += &styled("Heading1", t),
            Block::Text(t) => body += &format!("<w:p>{}</w:p>", run(t, "")),
            Block::Bullet(t) => body += &format!("<w:p><w:pPr><w:ind w:left=\"340\" w:hanging=\"227\"/></w:pPr>{}</w:p>", run(&format!("• {t}"), "")),
            Block::Picture(png, (w, h)) => {
                pictures.push(png.clone());
                let n = pictures.len();
                // 635 EMU are a twentieth of a point
                let cx = PAGE as usize * 635;
                let cy = cx * h / w;
                let draw = "http://schemas.openxmlformats.org/drawingml/2006";
                body += &format!(
                    "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"picture {n}\"/>\
                     <a:graphic xmlns:a=\"{draw}/main\"><a:graphicData uri=\"{draw}/picture\"><pic:pic xmlns:pic=\"{draw}/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"picture{n}.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
                     <pic:blipFill><a:blip r:embed=\"picture{n}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                     <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
                );
            }
            Block::Table { widths, head, rows } => {
                let all: u32 = widths.iter().sum();
                let widths: Vec<u32> = widths.iter().map(|w| w * PAGE / all).collect();
                let cell = |i: usize, t: &str, props: &str, fill: &str| {
                    let shade = if fill.is_empty() { String::new() } else { format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{fill}\"/>") };
                    format!("<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>{shade}<w:vAlign w:val=\"center\"/></w:tcPr><w:p><w:pPr><w:pStyle w:val=\"Cell\"/></w:pPr>{}</w:p></w:tc>", widths[i], run(t, props))
                };
                let side = |s: &str| format!("<w:{s} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFC7D1\"/>");
                let borders: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|s| side(s)).collect();
                body += &format!(
                    "<w:tbl><w:tblPr><w:tblW w:w=\"{PAGE}\" w:type=\"dxa\"/><w:tblBorders>{borders}</w:tblBorders><w:tblLayout w:type=\"fixed\"/>\
                     <w:tblCellMar><w:left w:w=\"85\" w:type=\"dxa\"/><w:right w:w=\"85\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>",
                    widths.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect::<String>()
                );
                if !head.is_empty() {
                    let cells: String = head.iter().enumerate().map(|(i, t)| cell(i, t, "<w:b/><w:color w:val=\"FFFFFF\"/>", "1F5FA8")).collect();
                    body += &format!("<w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>{cells}</w:tr>");
                }
                for r in rows {
                    let cells = r.iter().enumerate().map(|(i, (t, tone))| match tone {
                        Tone::Plain => cell(i, t, "", ""),
                        Tone::Strong => cell(i, t, "<w:b/>", ""),
                        Tone::Good => cell(i, t, "<w:b/><w:color w:val=\"1B7F3B\"/>", ""),
                        Tone::Bad => cell(i, t, "<w:b/><w:color w:val=\"C62828\"/>", "FDECEC"),
                    });
                    body += &format!("<w:tr><w:trPr><w:cantSplit/></w:trPr>{}</w:tr>", cells.collect::<String>());
                }
                body += "</w:tbl><w:p><w:pPr><w:spacing w:after=\"60\" w:line=\"120\" w:lineRule=\"exact\"/></w:pPr></w:p>";
            }
        }
    }
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let spaces = format!("xmlns:w=\"{w}\" xmlns:r=\"{RELATIONS}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"");
    let main = format!(
        "{XML}<w:document {spaces}><w:body>{body}<w:sectPr><w:footerReference w:type=\"default\" r:id=\"footer\"/><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
         <w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    let style = |id: &str, name: &str, para: &str, text: &str| {
        format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr>{para}</w:pPr><w:rPr>{text}</w:rPr></w:style>")
    };
    let styles = format!(
        "{XML}<w:styles xmlns:w=\"{w}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Microsoft JhengHei\" w:hAnsi=\"Microsoft JhengHei\" w:eastAsia=\"Microsoft JhengHei\" w:cs=\"Microsoft JhengHei\"/>\
         <w:sz w:val=\"20\"/><w:lang w:val=\"en-US\" w:eastAsia=\"zh-TW\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"80\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>{}{}{}</w:styles>",
        style("Title", "Title", "<w:spacing w:after=\"160\"/><w:jc w:val=\"center\"/>", "<w:b/><w:sz w:val=\"36\"/>"),
        style("Heading1", "heading 1", "<w:keepNext/><w:spacing w:before=\"240\" w:after=\"100\"/><w:outlineLvl w:val=\"0\"/>", "<w:b/><w:color w:val=\"1F5FA8\"/><w:sz w:val=\"26\"/>"),
        style("Cell", "Cell", "<w:spacing w:before=\"20\" w:after=\"20\"/>", "<w:sz w:val=\"18\"/>"),
    );
    let field = |f: &str| format!("<w:fldSimple w:instr=\"{f}\"><w:r><w:t>1</w:t></w:r></w:fldSimple>");
    let foot = format!("{XML}<w:ftr {spaces}><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{}{}{}{}</w:p></w:ftr>", run(&format!("{footer}　"), ""), field("PAGE"), run(" / ", ""), field("NUMPAGES"));
    let names: Vec<(String, String, String)> = (1..=pictures.len()).map(|n| (format!("picture{n}"), format!("media/picture{n}.png"), format!("word/media/picture{n}.png"))).collect();
    let mut links = vec![("styles", "styles", "styles.xml"), ("footer", "footer", "footer.xml")];
    links.extend(names.iter().map(|(id, target, _)| (id.as_str(), "image", target.as_str())));
    let mut files = vec![
        ("[Content_Types].xml", content_types(&[("/word/document.xml", "wordprocessingml.document.main"), ("/word/styles.xml", "wordprocessingml.styles"), ("/word/footer.xml", "wordprocessingml.footer")])),
        ("_rels/.rels", relations(&[("rId1", "officeDocument", "word/document.xml")])),
        ("word/document.xml", main.into_bytes()),
        ("word/_rels/document.xml.rels", relations(&links)),
        ("word/styles.xml", styles.into_bytes()),
        ("word/footer.xml", foot.into_bytes()),
    ];
    files.extend(names.iter().zip(pictures).map(|((_, _, path), png)| (path.as_str(), png)));
    zip(&files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_and_archives() {
        // check value of CRC-32
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z = zip(&[("a.txt", b"hello".to_vec()), ("b/c.txt", vec![])]);
        assert!(z.starts_with(b"PK\x03\x04") && z[z.len() - 22..].starts_with(b"PK\x05\x06"));
        // the index starts where its last record says
        let at = u32::from_le_bytes(z[z.len() - 6..z.len() - 2].try_into().unwrap()) as usize;
        assert!(z[at..].starts_with(b"PK\x01\x02"));
        assert_eq!(at, 30 + 5 + 5 + 30 + 7);
        assert_eq!(escape("a<b & \"c\"\u{7}"), "a&lt;b &amp; &quot;c&quot;");
    }
}
