//! Встроенные шрифты (JetBrains Mono, IBM Plex Mono, Space Mono; OFL) и раскладка строки в глифы.
//! Семейство состоит из нескольких файлов-подмножеств (латиница, кириллица): глиф берётся из первого, где он есть.

use std::io::Read;
use std::sync::Arc;

macro_rules! font_files {
    ($dir:literal, [$($file:literal),*]) => {
        &[$(include_bytes!(concat!("../../../assets/fonts/", $dir, "/", $file))),*]
    };
}

const FAMILIES: [(&str, &[&[u8]]); 3] = [
    (
        "JetBrains Mono",
        font_files!("jetbrains-mono", [
            "jetbrains-mono-latin-400-normal.woff",
            "jetbrains-mono-latin-ext-400-normal.woff",
            "jetbrains-mono-cyrillic-400-normal.woff",
            "jetbrains-mono-cyrillic-ext-400-normal.woff"
        ]),
    ),
    (
        "IBM Plex Mono",
        font_files!("ibm-plex-mono", [
            "ibm-plex-mono-latin-400-normal.woff",
            "ibm-plex-mono-latin-ext-400-normal.woff",
            "ibm-plex-mono-cyrillic-400-normal.woff",
            "ibm-plex-mono-cyrillic-ext-400-normal.woff"
        ]),
    ),
    ("Space Mono", font_files!("space-mono", ["space-mono-latin-400-normal.woff", "space-mono-latin-ext-400-normal.woff"])),
];

pub const FAMILY_NAMES: [&str; 3] = ["JetBrains Mono", "IBM Plex Mono", "Space Mono"];

/// WOFF 1.0 -> sfnt: таблицы распаковываются zlib, каталог собирается заново.
pub fn woff_to_sfnt(data: &[u8]) -> Result<Vec<u8>, String> {
    let be32 = |o: usize| u32::from_be_bytes(data[o..o + 4].try_into().unwrap());
    let be16 = |o: usize| u16::from_be_bytes(data[o..o + 2].try_into().unwrap());
    if data.len() < 44 || &data[0..4] != b"wOFF" {
        return Err("не WOFF 1.0".into());
    }
    let flavor = be32(4);
    let num = be16(12) as usize;
    let mut tables = Vec::new();
    for i in 0..num {
        let e = 44 + i * 20;
        let (tag, off, comp, orig, sum) = (be32(e), be32(e + 4) as usize, be32(e + 8) as usize, be32(e + 12) as usize, be32(e + 16));
        let raw = data.get(off..off + comp).ok_or("WOFF: таблица за концом файла")?;
        let bytes = if comp < orig {
            let mut out = Vec::with_capacity(orig);
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut out).map_err(|e| e.to_string())?;
            out
        } else {
            raw.to_vec()
        };
        tables.push((tag, sum, bytes));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(num as u16).to_be_bytes());
    let pow2 = 1usize << (usize::BITS - 1 - num.leading_zeros());
    out.extend_from_slice(&((pow2 * 16) as u16).to_be_bytes());
    out.extend_from_slice(&(pow2.trailing_zeros() as u16).to_be_bytes());
    out.extend_from_slice(&((num * 16 - pow2 * 16) as u16).to_be_bytes());
    let mut body = Vec::new();
    for (tag, sum, bytes) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&((12 + 16 * num + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        body.extend_from_slice(bytes);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    out.extend_from_slice(&body);
    Ok(out)
}

/// Один файл шрифта: данные sfnt и разобранное лицо.
pub struct FontFace {
    pub data: Arc<Vec<u8>>,
    face: ttf_parser::Face<'static>,
}

pub struct Fonts {
    /// Все лица всех семейств; индекс лица — его id в списке команд.
    pub faces: Vec<FontFace>,
    families: Vec<(&'static str, Vec<usize>)>,
}

/// Глиф строки: лицо, id глифа, x от начала строки.
#[derive(Clone, Copy, Debug)]
pub struct PlacedGlyph {
    pub face: u32,
    pub id: u16,
    pub x: f32,
}

impl Fonts {
    pub fn builtin() -> Fonts {
        let mut faces = Vec::new();
        let mut families = Vec::new();
        for (name, files) in FAMILIES {
            let mut ids = Vec::new();
            for file in files {
                let sfnt = woff_to_sfnt(file).expect("встроенный шрифт повреждён");
                let data = Arc::new(sfnt);
                // Лицо ссылается на данные, которые живут столько же, сколько Fonts (Arc в том же FontFace).
                let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(data.as_ptr(), data.len()) };
                let face = ttf_parser::Face::parse(bytes, 0).expect("встроенный шрифт не разбирается");
                ids.push(faces.len());
                faces.push(FontFace { data, face });
            }
            families.push((name, ids));
        }
        Fonts { faces, families }
    }

    fn family(&self, name: &str) -> &[usize] {
        self.families.iter().find(|(n, _)| *n == name).or_else(|| self.families.first()).map(|(_, ids)| ids.as_slice()).unwrap_or(&[])
    }

    fn glyph(&self, family: &[usize], ch: char) -> Option<(usize, ttf_parser::GlyphId)> {
        family.iter().find_map(|&i| self.faces[i].face.glyph_index(ch).map(|g| (i, g)))
    }

    /// Ширина строки в пикселях (measureText).
    pub fn measure(&self, family: &str, size: f32, text: &str) -> f32 {
        let fam = self.family(family);
        text.chars()
            .filter_map(|ch| self.glyph(fam, ch))
            .map(|(i, g)| {
                let f = &self.faces[i].face;
                f.glyph_hor_advance(g).unwrap_or(0) as f32 * size / f.units_per_em() as f32
            })
            .sum()
    }

    /// Строка в глифы с x-позициями.
    pub fn layout(&self, family: &str, size: f32, text: &str) -> Vec<PlacedGlyph> {
        let fam = self.family(family);
        let mut x = 0.0;
        let mut out = Vec::new();
        for ch in text.chars() {
            let Some((i, g)) = self.glyph(fam, ch) else { continue };
            let f = &self.faces[i].face;
            out.push(PlacedGlyph { face: i as u32, id: g.0, x });
            x += f.glyph_hor_advance(g).unwrap_or(0) as f32 * size / f.units_per_em() as f32;
        }
        out
    }

    /// Смещение базовой линии от y для textBaseline (по первому лицу семейства).
    pub fn baseline_offset(&self, family: &str, size: f32, baseline: &str) -> f32 {
        let Some(&i) = self.family(family).first() else { return 0.0 };
        let f = &self.faces[i].face;
        let s = size / f.units_per_em() as f32;
        let (asc, desc) = ((f.ascender() as f32 * s).round(), (-f.descender() as f32 * s).round());
        match baseline {
            "middle" => (asc - desc) / 2.0,
            "top" | "hanging" => asc,
            "bottom" | "ideographic" => -desc,
            _ => 0.0,
        }
    }
}
