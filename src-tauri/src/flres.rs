//! The small .dll that holds a Freelancer mod's in-game text: names (as strings) and infocards
//! (as XML). Freelancer finds text by number: each .dll listed in freelancer.ini has 65,536 of
//! them, names from 1 and infocards from 32,768.

use std::collections::HashMap;

/// How many names, and how many infocards, one .dll has room for.
const LIMIT: usize = 32_768;

#[derive(Default)]
pub struct TextDll {
    names: Vec<String>,
    infocards: Vec<String>,
    seen: HashMap<(bool, String), u32>,
}

impl TextDll {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.infocards.is_empty()
    }

    /// Add a text and get its number within the .dll. The same text is only kept once.
    pub fn add(&mut self, text: &str, infocard: bool) -> Result<u32, String> {
        let text = text.replace("\\n", "\n");
        // Names count from 1, as Freelancer Mod Manager's do.
        if self.names.is_empty() { self.names.push(String::new()); }
        let list = if infocard { &mut self.infocards } else { &mut self.names };
        let key = (infocard, text);
        // Rumours use blank texts as separate numbers, so those are never shared.
        if let Some(id) = self.seen.get(&key).filter(|_| key.1 != " ") {
            return Ok(*id);
        }
        if list.len() >= LIMIT {
            return Err("it has more in-game texts than Freelancer has room for".into());
        }
        let id = (list.len() + if infocard { LIMIT } else { 0 }) as u32;
        list.push(key.1.clone());
        self.seen.insert(key, id);
        Ok(id)
    }

    /// The .dll itself: a Windows file with nothing in it but these texts.
    pub fn build(&self) -> Vec<u8> {
        fn utf16(s: &str) -> Vec<u8> {
            s.encode_utf16().flat_map(u16::to_le_bytes).collect()
        }
        // Windows keeps strings in blocks of 16, each with its length first.
        let strings: Vec<(u32, Vec<u8>)> = self.names.chunks(16).enumerate().map(|(i, block)| {
            let mut data = Vec::new();
            for n in 0..16 {
                let text: Vec<u8> = block.get(n).map(|t| utf16(t)).unwrap_or_default();
                let len = (text.len() / 2).min(usize::from(u16::MAX));
                data.extend((len as u16).to_le_bytes());
                data.extend(&text[..len * 2]);
            }
            (i as u32 + 1, data)
        }).collect();
        let infocards: Vec<(u32, Vec<u8>)> = self.infocards.iter().enumerate().map(|(i, t)| {
            // XML starts with a mark that says it's UTF-16.
            let text = if t.starts_with('<') { format!("\u{feff}{t}") } else { t.clone() };
            ((i + LIMIT) as u32, utf16(&text))
        }).collect();
        const RT_STRING: u32 = 6;
        const RT_HTML: u32 = 23;
        let types: Vec<(u32, Vec<(u32, Vec<u8>)>)> = [(RT_STRING, strings), (RT_HTML, infocards)].into_iter().filter(|(_, l)| !l.is_empty()).collect();
        wrap_in_dll(&resource_section(&types))
    }
}

const SECTION_AT: u32 = 0x1000;

/// A resource section: a directory of kinds, then of numbers, then of languages, then the data.
fn resource_section(types: &[(u32, Vec<(u32, Vec<u8>)>)]) -> Vec<u8> {
    fn directory(out: &mut Vec<u8>, entries: impl ExactSizeIterator<Item = (u32, u32)>) {
        out.extend([0; 14]);
        out.extend((entries.len() as u16).to_le_bytes());
        for (id, at) in entries {
            out.extend(id.to_le_bytes());
            out.extend(at.to_le_bytes());
        }
    }
    const DEEPER: u32 = 0x8000_0000;
    let count: usize = types.iter().map(|(_, l)| l.len()).sum();
    let names_at = 16 + 8 * types.len();
    let langs_at = names_at + types.iter().map(|(_, l)| 16 + 8 * l.len()).sum::<usize>();
    let leaves_at = langs_at + 24 * count;
    let data_at = leaves_at + 16 * count;

    let mut out = Vec::new();
    let mut at = names_at;
    directory(&mut out, types.iter().map(|(id, l)| { let here = at; at += 16 + 8 * l.len(); (*id, DEEPER | here as u32) }).collect::<Vec<_>>().into_iter());
    let mut n = 0;
    for (_, list) in types {
        directory(&mut out, list.iter().map(|(id, _)| { n += 1; (*id, DEEPER | (langs_at + 24 * (n - 1)) as u32) }).collect::<Vec<_>>().into_iter());
    }
    for i in 0..count {
        directory(&mut out, [(0, (leaves_at + 16 * i) as u32)].into_iter());
    }
    let mut at = data_at;
    for (_, data) in types.iter().flat_map(|(_, l)| l) {
        out.extend((SECTION_AT + at as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend([0; 8]);
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in types.iter().flat_map(|(_, l)| l) {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// The headers of a 32-bit .dll with one section, .rsrc.
fn wrap_in_dll(section: &[u8]) -> Vec<u8> {
    const FILE_ALIGN: usize = 0x200;
    let size = section.len() as u32;
    let on_disk = section.len().next_multiple_of(FILE_ALIGN) as u32;
    let mut f: Vec<u8> = Vec::with_capacity(FILE_ALIGN + on_disk as usize);
    let u16s = |f: &mut Vec<u8>, v: &[u16]| v.iter().for_each(|n| f.extend(n.to_le_bytes()));
    let u32s = |f: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|n| f.extend(n.to_le_bytes()));
    f.extend(b"MZ");
    f.resize(0x3C, 0);
    u32s(&mut f, &[0x40]);
    f.extend(b"PE\0\0");
    // x86, one section, no date, no symbols, size of what follows, "a 32-bit .dll".
    u16s(&mut f, &[0x14C, 1]);
    u32s(&mut f, &[0, 0, 0]);
    u16s(&mut f, &[224, 0x2102]);
    u16s(&mut f, &[0x10B, 0]);
    // No code: only data. Then where it likes to be loaded, and how it's aligned.
    u32s(&mut f, &[0, on_disk, 0, 0, SECTION_AT, SECTION_AT, 0x1000_0000, 0x1000, FILE_ALIGN as u32]);
    u16s(&mut f, &[4, 0, 0, 0, 4, 0]);
    u32s(&mut f, &[0, SECTION_AT + size.next_multiple_of(0x1000), FILE_ALIGN as u32, 0]);
    // For Windows programs; its data mustn't run as code.
    u16s(&mut f, &[2, 0x100]);
    u32s(&mut f, &[0x10_0000, 0x1000, 0x10_0000, 0x1000, 0, 16]);
    for i in 0..16 {
        u32s(&mut f, &if i == 2 { [SECTION_AT, size] } else { [0, 0] });
    }
    f.extend(b".rsrc\0\0\0");
    u32s(&mut f, &[size, SECTION_AT, on_disk, FILE_ALIGN as u32, 0, 0, 0, 0x4000_0040]);
    f.resize(FILE_ALIGN, 0);
    f.extend(section);
    f.resize(FILE_ALIGN + on_disk as usize, 0);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_texts_and_keeps_each_once() {
        let mut dll = TextDll::default();
        assert_eq!(dll.add("Beam", false), Ok(1));
        assert_eq!(dll.add("Gun", false), Ok(2));
        assert_eq!(dll.add("Beam", false), Ok(1));
        assert_eq!(dll.add("Beam", true), Ok(32_768));
        assert_eq!(dll.add(" ", false), Ok(3));
        assert_eq!(dll.add(" ", false), Ok(4));
    }

    #[test]
    fn builds_a_dll_with_the_texts() {
        let mut dll = TextDll::default();
        for i in 0..20 { dll.add(&format!("Name {i}"), false).unwrap(); }
        dll.add("<RDL><TEXT>Größe</TEXT></RDL>", true).unwrap();
        let f = dll.build();
        assert_eq!((&f[..2], &f[0x40..0x44], f.len() % 0x200), (&b"MZ"[..], &b"PE\0\0"[..], 0));
        let find = |s: &str| { let b: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect(); f.windows(b.len()).any(|w| w == b) };
        assert!(find("\u{7}Name 19") && find("\u{feff}<RDL><TEXT>Größe"));
    }

    /// Windows itself can read a name back.
    #[test]
    #[cfg(windows)]
    fn windows_reads_the_texts() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryExW(name: *const u16, file: *mut core::ffi::c_void, flags: u32) -> *mut core::ffi::c_void;
            fn FindResourceW(module: *mut core::ffi::c_void, name: *const u16, kind: *const u16) -> *mut core::ffi::c_void;
            fn FreeLibrary(module: *mut core::ffi::c_void) -> i32;
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn LoadStringW(module: *mut core::ffi::c_void, id: u32, text: *mut u16, len: i32) -> i32;
        }
        let mut dll = TextDll::default();
        for i in 0..20 { dll.add(&format!("Name {i}"), false).unwrap(); }
        dll.add("<RDL/>", true).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("t.dll");
        std::fs::write(&path, dll.build()).unwrap();
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        unsafe {
            let module = LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 2);
            assert!(!module.is_null());
            let mut text = [0u16; 32];
            let len = LoadStringW(module, 20, text.as_mut_ptr(), 32);
            assert_eq!(String::from_utf16_lossy(&text[..len as usize]), "Name 19");
            assert!(!FindResourceW(module, 32_768 as *const u16, 23 as *const u16).is_null());
            FreeLibrary(module);
        }
    }
}
