//! Freelancer mod scripts (script.xml): reading them, and making the edits they describe to the
//! game's .ini files.
//!
//! The format is the one Freelancer Mod Manager documents in its guide for mod makers, plus the
//! methods later versions added. It only looks like XML: tags start a line, and text isn't escaped.
//! Text is kept as one character per byte, so files come out with exactly the bytes they had.

use std::collections::{BTreeMap, HashMap};

pub type Lines = Vec<String>;

// Text and Freelancer's own file formats

pub fn to_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

pub fn to_bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| if (c as u32) < 256 { c as u32 as u8 } else { b'?' }).collect()
}

/// Characters 0x80 to 0x9F in Windows' Western code page, which most mods are written in.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Text for people to read: UTF-8 if the bytes are, otherwise Windows' Western code page.
pub fn readable(text: &str) -> String {
    match String::from_utf8(to_bytes(text)) {
        Ok(s) => s,
        Err(_) => text.chars().map(|c| match c as u32 { n @ 0x80..=0x9f => CP1252[n as usize - 0x80], _ => c }).collect(),
    }
}

/// Lines with the spaces around them removed.
pub fn split_lines(text: &str) -> Lines {
    let mut lines: Lines = text.split('\n').map(|l| l.trim().to_string()).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

pub fn join_lines(lines: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in lines {
        out.extend(to_bytes(l));
        out.extend(b"\r\n");
    }
    out
}

/// The lines of a game file, turning the game's packed .ini format and its scrambled saved games
/// into plain text first.
pub fn read_lines(bytes: &[u8]) -> Result<Lines, String> {
    if bytes.starts_with(b"BINI") {
        return unpack_bini(bytes);
    }
    if let Some(body) = bytes.strip_prefix(b"FLS1") {
        let plain: Vec<u8> = body.iter().enumerate().map(|(i, b)| b ^ (0x80 | b"Gene"[i % 4].wrapping_add(i as u8))).collect();
        return Ok(split_lines(&to_text(&plain)));
    }
    Ok(split_lines(&to_text(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))))
}

/// Freelancer's packed .ini: sections of entries, whose words point into a table of names.
fn unpack_bini(b: &[u8]) -> Result<Lines, String> {
    let bad = || "it's a damaged Freelancer .ini file".to_string();
    let u16_at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize).ok_or_else(bad);
    let u32_at = |i: usize| b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(bad);
    if u32_at(4)? != 1 {
        return Err("it's packed in a way Modnip doesn't know".into());
    }
    let table = u32_at(8)? as usize;
    let names = b.get(table..).ok_or_else(bad)?;
    let name = |i: usize| -> Result<String, String> {
        let s = names.get(i..).ok_or_else(bad)?;
        Ok(to_text(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]))
    };
    let mut lines = Lines::new();
    let mut at = 12;
    while at < table {
        lines.push(format!("[{}]", name(u16_at(at)?)?));
        let entries = u16_at(at + 2)?;
        at += 4;
        for _ in 0..entries {
            let mut line = name(u16_at(at)?)?;
            let values = *b.get(at + 2).ok_or_else(bad)?;
            at += 3;
            for v in 0..values {
                line.push_str(if v == 0 { " = " } else { ", " });
                let raw = u32_at(at + 1)?;
                match b[at] {
                    0 => line.push_str(if raw != 0 { "true" } else { "false" }),
                    1 => line.push_str(&(raw as i32).to_string()),
                    2 => line.push_str(&f32::from_bits(raw).to_string()),
                    3 => line.push_str(&name(raw as usize)?),
                    _ => return Err(bad()),
                }
                at += 5;
            }
            lines.push(line);
        }
        lines.push(String::new());
    }
    Ok(lines)
}

// The tags

#[derive(Debug, Default)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    text: Lines,
    children: Vec<Node>,
    /// "script.xml, line 12".
    place: String,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// A setting, written as an attribute or as a tag of its own.
    fn get(&self, name: &str) -> Option<String> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
            .or_else(|| self.child(name).map(|c| c.text.concat()))
            .map(|v| v.trim().to_string())
    }
    fn is_true(&self, name: &str) -> bool {
        self.get(name).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
    fn number(&self, name: &str) -> Option<i64> {
        self.get(name).and_then(|v| v.parse().ok())
    }
}

/// Every tag a script can have. Anything else in angle brackets is just text.
const TAGS: &[&str] = &[
    "script", "header", "scriptversion", "name", "savesafe", "exclusive", "author", "modurl", "modversion", "modupdateurl",
    "description", "options", "option", "item", "id", "value", "checked", "stringdata", "xmldata", "data", "section", "dest", "source",
    "file", "method", "numtimes", "ignoreerrors", "newfile", "sourcefile", "newfilename", "scanfile", "start", "next", "after",
];

fn strip_comments(text: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    let (mut comment, mut cdata) = (false, false);
    for line in split_lines(text) {
        if cdata || line == "<![CDATA[" {
            cdata = line != "]]>";
            out.push(Some(line));
            continue;
        }
        let (mut kept, mut rest, mut cut) = (String::new(), line.as_str(), comment);
        loop {
            if comment {
                let Some(end) = rest.find("-->") else { break };
                rest = &rest[end + 3..];
                comment = false;
            }
            let Some(start) = rest.find("<!--") else { kept.push_str(rest); break };
            kept.push_str(&rest[..start]);
            rest = &rest[start + 4..];
            (comment, cut) = (true, true);
        }
        let kept = kept.trim().to_string();
        // A line that was only a comment is gone, rather than an empty line.
        out.push((!(cut && kept.is_empty())).then_some(kept));
    }
    out
}

/// "<name a="b" c=d>" at the start of `s`: the tag, whether it closes itself, and what follows.
fn open_tag(s: &str) -> Option<(Node, bool, &str)> {
    let body = s.strip_prefix('<')?;
    let len = body.find(|c: char| !c.is_ascii_alphanumeric())?;
    let name = body[..len].to_ascii_lowercase();
    if !TAGS.contains(&name.as_str()) {
        return None;
    }
    let mut node = Node { name, ..Default::default() };
    let mut rest = body[len..].trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("/>") {
            return Some((node, true, after));
        }
        if let Some(after) = rest.strip_prefix('>') {
            return Some((node, false, after));
        }
        let end = rest.find(|c: char| c == '=' || c == '>' || c.is_whitespace())?;
        let key = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            if let Some(quoted) = after.strip_prefix('"') {
                let close = quoted.find('"')?;
                value = quoted[..close].to_string();
                rest = quoted[close + 1..].trim_start();
            } else {
                let close = after.find(|c: char| c == '>' || c.is_whitespace())?;
                value = after[..close].to_string();
                rest = after[close..].trim_start();
            }
        }
        if !key.is_empty() {
            node.attrs.push((key, value));
        } else if value.is_empty() {
            return None;
        }
    }
}

fn close_tag(s: &str) -> Option<(String, &str)> {
    let body = s.strip_prefix("</")?;
    let end = body.find('>')?;
    let name = body[..end].trim().to_ascii_lowercase();
    TAGS.contains(&name.as_str()).then(|| (name, &body[end + 1..]))
}

fn parse_tags(file: &str, text: &str) -> Result<Vec<Node>, String> {
    let mut open: Vec<Node> = vec![Node::default()];
    fn close(open: &mut Vec<Node>) {
        if let Some(done) = (open.len() > 1).then(|| open.pop()).flatten() {
            open.last_mut().unwrap().children.push(done);
        }
    }
    let mut cdata = false;
    for (i, line) in strip_comments(text).into_iter().enumerate() {
        let Some(line) = line else { continue };
        if cdata || line == "<![CDATA[" {
            if cdata && line != "]]>" {
                open.last_mut().unwrap().text.push(line.clone());
            }
            cdata = line != "]]>";
            continue;
        }
        let mut rest = line.as_str();
        let mut first = true;
        while first || !rest.is_empty() {
            let current = open.last().unwrap().name.clone();
            // The text of an infocard is full of tags of its own.
            let raw = current == "stringdata" || current == "xmldata";
            if let Some((name, after)) = close_tag(rest).filter(|(n, _)| !raw || *n == current) {
                if open.iter().skip(1).any(|n| n.name == name) {
                    while open.last().unwrap().name != name {
                        close(&mut open);
                    }
                    close(&mut open);
                }
                rest = after.trim();
            } else if let Some((mut node, closed, after)) = open_tag(rest).filter(|_| !raw) {
                node.place = format!("{file}, line {}", i + 1);
                open.push(node);
                if closed {
                    close(&mut open);
                }
                rest = after.trim();
            } else {
                // Text, up to this tag's end if that's on the same line.
                let end = rest.to_ascii_lowercase().find(&format!("</{current}>")).filter(|_| !current.is_empty()).unwrap_or(rest.len());
                open.last_mut().unwrap().text.push(rest[..end].trim().to_string());
                rest = &rest[end..];
            }
            first = false;
        }
    }
    if cdata {
        return Err(format!("{file} has a <![CDATA[ that never ends"));
    }
    while open.len() > 1 {
        close(&mut open);
    }
    Ok(open.pop().unwrap().children)
}

// The script

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: i64,
    pub name: String,
    values: Lines,
    sources: Vec<Lines>,
}

/// Something the mod lets you choose. The first item is the usual choice.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: i64,
    pub name: String,
    pub items: Vec<Item>,
    /// Only a heading between the choices.
    pub label: bool,
    /// On or off: item 1 or item 0.
    pub checkbox: bool,
}

impl Choice {
    /// The item chosen, or the usual one when nothing (or something that's gone) was chosen.
    pub fn picked(&self, chosen: &BTreeMap<i64, i64>) -> Option<&Item> {
        self.items.iter().find(|i| chosen.get(&self.id) == Some(&i.id)).or(self.items.first())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    CopyFile, RenameFile, FileAppend, FileInsert, FileReplace, FileTransform, HexEdit,
    SectionAppend, SectionModify, SectionDelete, SectionInsert, SectionReplace, SectionTransform, MultiSectionReplace,
}

impl Method {
    fn parse(name: &str) -> Option<Method> {
        Some(match name {
            "copyfile" => Method::CopyFile,
            "renamefile" => Method::RenameFile,
            "append" | "fileappend" => Method::FileAppend,
            "insert" | "fileinsert" => Method::FileInsert,
            "replace" | "filereplace" => Method::FileReplace,
            "transform" | "filetransform" => Method::FileTransform,
            "hexedit" => Method::HexEdit,
            "sectionappend" => Method::SectionAppend,
            "sectionmodify" => Method::SectionModify,
            "sectiondelete" | "deletesection" => Method::SectionDelete,
            "sectioninsert" => Method::SectionInsert,
            "sectionreplace" => Method::SectionReplace,
            "sectiontransform" => Method::SectionTransform,
            "multisectionreplace" => Method::MultiSectionReplace,
            _ => return None,
        })
    }
    fn on_sections(self) -> bool {
        !matches!(self, Method::CopyFile | Method::RenameFile | Method::FileAppend | Method::FileInsert | Method::FileReplace | Method::FileTransform | Method::HexEdit)
    }
    fn has_dest(self) -> bool {
        matches!(self, Method::SectionInsert | Method::SectionReplace | Method::SectionTransform)
    }
}

/// How many times an edit is made: a number, everywhere it fits, or while the sections follow
/// one after the other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Times { Count(usize), All, Group }

/// Which choices an edit is for: any of these, or none of them. No item means any of its items.
#[derive(Debug, Clone, Default, PartialEq)]
struct When {
    not: bool,
    any: Vec<(i64, Option<i64>)>,
}

impl When {
    fn parse(s: &str) -> When {
        let s = s.trim();
        let (not, s) = match s.strip_prefix('!') { Some(r) => (true, r), None => (false, s) };
        let any = s.split(',').filter_map(|p| {
            let (o, i) = match p.split_once(':') { Some((o, i)) => (o, Some(i.trim().parse().ok()?)), None => (p, None) };
            Some((o.trim().parse().ok()?, i))
        }).collect();
        When { not, any }
    }
}

/// One <data> tag: a change to one file.
#[derive(Debug, Clone)]
pub struct Edit {
    pub file: String,
    pub method: Method,
    pub place: String,
    pub new_file: bool,
    pub ignore_errors: bool,
    /// copyfile: the file in the mod. renamefile: the new name (none removes the file).
    pub other: Option<String>,
    /// Look for GENERATE… and OPTION macros in the file afterwards.
    pub resources: bool,
    pub option_values: bool,
    when: When,
    times: Times,
    start: Option<usize>,
    next: Option<i64>,
    after: bool,
    sections: Vec<Lines>,
    dests: Vec<Lines>,
    pub sources: Vec<Lines>,
}

#[derive(Debug, Default)]
pub struct Script {
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub exclusive: bool,
    /// Saved games still work without the mod.
    pub save_safe: bool,
    pub choices: Vec<Choice>,
    pub edits: Vec<Edit>,
    /// Texts the macros can use by name.
    pub strings: HashMap<String, String>,
    pub infocards: HashMap<String, String>,
}

fn trim_blank(mut lines: Lines) -> Lines {
    while lines.last().is_some_and(String::is_empty) { lines.pop(); }
    let skip = lines.iter().take_while(|l| l.is_empty()).count();
    lines.split_off(skip)
}

fn without_blank(lines: &[String]) -> Lines {
    lines.iter().filter(|l| !l.is_empty()).cloned().collect()
}

fn separator(line: &str) -> bool {
    line.starts_with('-') && line.chars().all(|c| c == '-')
}

/// Lines split into runs at each line that `at` picks (which starts the next run).
fn runs(lines: &[String], at: impl Fn(&str) -> bool) -> Vec<Lines> {
    let mut out: Vec<Lines> = Vec::new();
    for l in lines {
        if out.is_empty() || at(l) { out.push(Lines::new()); }
        out.last_mut().unwrap().push(l.clone());
    }
    out
}

impl Script {
    /// `files`: script.xml first, then the mod's other .xml files by name; they add to it.
    pub fn parse(files: &[(String, Vec<u8>)]) -> Result<Script, String> {
        let mut all: Vec<Node> = Vec::new();
        for (name, bytes) in files {
            let text = to_text(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes));
            for node in parse_tags(name, &text)? {
                if node.name == "script" { all.extend(node.children) } else { all.push(node) }
            }
        }
        let root = Node { children: all, ..Default::default() };
        let mut script = Script::default();
        let mut usual = When::default();
        if let Some(header) = root.child("header") {
            let text = |n: &str| readable(&header.get(n).unwrap_or_default());
            (script.name, script.author, script.version) = (text("name"), text("author"), text("modversion"));
            script.description = readable(&header.child("description").map(|d| trim_blank(d.text.clone()).join("\n")).unwrap_or_default());
            (script.exclusive, script.save_safe) = (header.is_true("exclusive"), header.is_true("savesafe"));
            if let Some(options) = header.child("options") {
                usual = options.get("default").map(|d| When::parse(&d)).unwrap_or_default();
                script.choices = read_choices(options);
            }
        }
        for (tag, into) in [("stringdata", &mut script.strings), ("xmldata", &mut script.infocards)] {
            for node in root.all(tag) {
                let attr = |n: &str| node.attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                let Some(name) = attr("name") else { return Err(format!("{}: a <{tag}> has no name", node.place)) };
                into.insert(name.trim().to_lowercase(), attr("data").unwrap_or_else(|| join_text(&node.text)));
            }
        }
        // What a <data> leaves out is taken from the one before it.
        let mut last: (Option<String>, Option<Method>, When) = Default::default();
        let groups = std::iter::once((&root, usual))
            .chain(root.all("option").map(|o| (o, When::parse(&o.get("items").unwrap_or_default()))));
        for (group, usual) in groups {
            for node in group.all("data") {
                let edit = read_edit(node, &usual, &mut last).map_err(|e| format!("{}: {e}", node.place))?;
                script.edits.push(edit);
            }
        }
        Ok(script)
    }

    /// Whether this edit is for the choices made.
    pub fn wanted(&self, edit: &Edit, chosen: &BTreeMap<i64, i64>) -> bool {
        if edit.when.any.is_empty() {
            return true;
        }
        let hit = edit.when.any.iter().any(|(option, item)| {
            let picked = self.choices.iter().find(|c| c.id == *option).and_then(|c| c.picked(chosen));
            picked.is_some_and(|p| item.is_none_or(|i| i == p.id))
        });
        hit != edit.when.not
    }

    /// Put the chosen values in place of OPTION(id), and the chosen lines in place of OPTION[id].
    pub fn fill_options(&self, lines: &mut Lines, chosen: &BTreeMap<i64, i64>) -> Result<(), String> {
        let mut i = 0;
        while i < lines.len() {
            let mut from = 0;
            let mut step = 1;
            while let Some(at) = lines[i][from..].find("OPTION").map(|p| p + from) {
                let args = &lines[i][at + 6..];
                let end = match args.chars().next() { Some('(') => ')', Some('[') => ']', _ => { from = at + 6; continue } };
                let Some(len) = args.find(end) else { from = at + 6; continue };
                let mut parts = args[1..len].split(',').map(|p| p.trim().parse::<i64>());
                let (Some(Ok(id)), n) = (parts.next(), parts.next().unwrap_or(Ok(1))) else { from = at + 6; continue };
                let line = lines[i].clone();
                let missing = || format!("“{line}” needs an option the script doesn't have");
                let item = self.choices.iter().find(|c| c.id == id).and_then(|c| c.picked(chosen)).ok_or_else(missing)?;
                let n = n.ok().and_then(|n| usize::try_from(n - 1).ok()).ok_or_else(missing)?;
                if end == ']' {
                    let new = item.sources.get(n).ok_or_else(missing)?.clone();
                    step = new.len();
                    lines.splice(i..=i, new);
                    break;
                }
                let value = item.values.get(n).ok_or_else(missing)?;
                lines[i].replace_range(at..at + 6 + len + 1, value);
                from = at + value.len();
            }
            i += step;
        }
        Ok(())
    }
}

/// The lines of a text, put together as one: with a space where two words would meet.
fn join_text(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines.iter().filter(|l| !l.is_empty()) {
        if !out.is_empty() && !out.ends_with('>') && !l.starts_with('<') { out.push(' '); }
        out.push_str(l);
    }
    out
}

fn read_choices(options: &Node) -> Vec<Choice> {
    let mut choices: Vec<Choice> = Vec::new();
    for node in options.all("option") {
        let id = node.number("id").unwrap_or_else(|| choices.last().map_or(1, |c| c.id + 1));
        let mut items: Vec<Item> = Vec::new();
        for item in node.all("item") {
            let mut values = without_blank(&item.text);
            if values.is_empty() { values.extend(item.get("value")); }
            items.push(Item {
                id: item.number("id").unwrap_or_else(|| items.last().map_or(1, |i| i.id + 1)),
                name: readable(&item.get("name").unwrap_or_default()),
                values,
                sources: item.all("source").map(|s| s.text.clone()).collect(),
            });
        }
        let checkbox = id >= 0 && items.is_empty();
        if checkbox {
            let on = i64::from(node.is_true("checked"));
            items = [on, 1 - on].map(|id| Item { id, name: if id == 1 { "Yes" } else { "No" }.into(), values: Lines::new(), sources: Vec::new() }).into();
        }
        choices.push(Choice { id, name: readable(&node.get("name").unwrap_or_default()), items, label: id < 0, checkbox });
    }
    choices
}

fn read_edit(node: &Node, usual: &When, last: &mut (Option<String>, Option<Method>, When)) -> Result<Edit, String> {
    if let Some(file) = node.get("file") { last.0 = Some(file); }
    let file = last.0.clone().filter(|f| !f.is_empty()).ok_or("this <data> doesn't say which file it changes")?;
    if let Some(name) = node.get("method") {
        last.1 = Some(Method::parse(&name.to_lowercase()).ok_or_else(|| format!("“{name}” isn't a kind of change Modnip knows"))?);
    }
    let mut method = last.1.ok_or("this <data> doesn't say what kind of change it is")?;
    let when = match node.get("options") {
        Some(o) if o == "^" => last.2.clone(),
        Some(o) => { last.2 = When::parse(&o); last.2.clone() }
        None => usual.clone(),
    };
    let times = match node.get("numtimes").map(|t| t.to_lowercase()) {
        None => Times::Count(1),
        Some(t) if t == "all" => Times::All,
        Some(t) if t == "group" => Times::Group,
        Some(t) => match t.parse::<i64>() { Ok(n) if n < 1 => Times::All, Ok(n) => Times::Count(n as usize), Err(_) => Times::Count(1) },
    };
    let mut sections: Vec<Lines> = Vec::new();
    for s in node.all("section") {
        if s.attrs.iter().any(|(k, _)| k == "header") {
            return Err("it uses a way of writing sections (header=) that Modnip can't read yet".into());
        }
        let lines = without_blank(&s.text);
        for _ in 0..s.number("numinstances").unwrap_or(1).clamp(1, 10_000) {
            sections.push(lines.clone());
        }
    }
    let mut dests: Vec<Lines> = node.all("dest").map(|d| trim_blank(d.text.clone())).collect();
    let mut sources: Vec<Lines> = node.all("source").map(|s| s.text.clone()).collect();
    // The short form: everything straight inside <data>, or a <section> with its lines, "-", dest, "-", source.
    let plain = trim_blank(node.text.clone());
    if plain.iter().any(|l| !l.is_empty() && !l.starts_with(';')) {
        match method {
            Method::FileAppend | Method::HexEdit => sources.push(plain),
            m if !m.on_sections() => for block in runs(&plain, str::is_empty) {
                let block = without_blank(&block);
                let Some(cut) = block.iter().position(|l| separator(l)) else { return Err("a “-” line is missing between the old and new lines".into()) };
                dests.push(block[..cut].to_vec());
                sources.push(block[cut + 1..].to_vec());
            },
            _ => sections.push(without_blank(&plain)),
        }
    }
    if method.on_sections() && method != Method::MultiSectionReplace && sections.iter().any(|s| s.iter().any(|l| separator(l)) || s.iter().skip(1).any(|l| l.starts_with('['))) {
        for block in std::mem::take(&mut sections).iter().flat_map(|s| runs(s, |l| l.starts_with('['))) {
            let mut parts = block.split(|l| separator(l)).map(<[String]>::to_vec);
            sections.push(parts.next().unwrap_or_default());
            if method.has_dest() { dests.extend(parts.next()); }
            if method != Method::SectionDelete { sources.extend(parts.next()); }
        }
    }
    if method == Method::MultiSectionReplace {
        // From one section up to and including another; one alone is both.
        let mut pairs = Vec::new();
        for s in std::mem::take(&mut sections) {
            let blocks = runs(&s, |l| l.starts_with('['));
            let mut i = 0;
            while i < blocks.len() {
                let (mut from, mut upto) = (blocks[i].clone(), vec![blocks[i][0].clone()]);
                if from.last().is_some_and(|l| separator(l)) && i + 1 < blocks.len() {
                    from.pop();
                    i += 1;
                    upto = blocks[i].clone();
                }
                pairs.extend([from, upto]);
                i += 1;
            }
        }
        sections = pairs;
    }
    // "append" with a section adds to that section.
    if method == Method::FileAppend && !sections.is_empty() { method = Method::SectionAppend; }

    let (s, d, r) = (sections.len(), dests.len(), sources.len());
    if method.on_sections() && s == 0 { return Err("it doesn't say which section to change".into()); }
    if sections.iter().any(|l| !l.first().is_some_and(|h| h.starts_with('['))) { return Err("a section doesn't start with its [name]".into()); }
    let blank = |all: &[Lines]| all.iter().any(Vec::is_empty);
    let wrong = match method {
        Method::CopyFile | Method::RenameFile | Method::SectionDelete => false,
        Method::FileAppend | Method::HexEdit => r != 1,
        Method::SectionAppend | Method::SectionModify => r == 0,
        Method::FileInsert => r == 0 || (d != 0 && d != r),
        Method::FileReplace => d == 0 || blank(&dests) || (r > 1 && r != d),
        Method::FileTransform => d != 1 || r != 1 || dests[0].len() != sources[0].len(),
        Method::SectionInsert => r == 0 || (d != 0 && d != r),
        Method::SectionTransform => d == 0 || d != r || dests.iter().zip(&sources).any(|(a, b)| a.len() != b.len()),
        Method::SectionReplace => blank(&dests) || match (d, r) {
            (0, r) => r != s,
            (d, 0) => d != s && d != 1,
            (d, 1) if d != 1 => d != s && s != 1,
            (d, r) => d != r,
        },
        Method::MultiSectionReplace => r != 0 && r * 2 != s,
    };
    if wrong { return Err("its sections, old lines and new lines don't match up".into()); }
    let mentions = |word: &str| sources.iter().flatten().any(|l| l.contains(word));
    let scan = node.get("scanfile").unwrap_or_default().to_lowercase();
    Ok(Edit {
        file, method, when, times,
        place: node.place.clone(),
        new_file: node.is_true("newfile"),
        ignore_errors: node.is_true("ignoreerrors"),
        other: node.get(if method == Method::CopyFile { "sourcefile" } else { "newfilename" }).filter(|f| !f.is_empty()),
        resources: mentions("GENERATE") || scan == "true" || scan == "resources",
        option_values: mentions("OPTION") || scan == "true" || scan == "options",
        start: node.number("start").and_then(|n| usize::try_from(n - 1).ok()),
        next: node.number("next"),
        after: node.is_true("after"),
        sections, dests, sources,
    })
}

// Finding and changing lines

fn same_value(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    match (a.parse::<f64>(), b.parse::<f64>()) {
        // Tools write the game's numbers with different numbers of decimals.
        (Ok(x), Ok(y)) => (x - y).abs() <= 1e-6 * x.abs().max(1.0),
        _ => false,
    }
}

/// Whether two .ini lines say the same, whatever their spacing, case or number of decimals.
/// "key" alone, "key =" and "key = true" are the same to the game.
pub fn same_line(a: &str, b: &str) -> bool {
    fn parts(l: &str) -> (&str, &str) {
        let (k, v) = l.split_once('=').unwrap_or((l, ""));
        (k.trim(), if v.trim().is_empty() && !k.trim().is_empty() { "true" } else { v.trim() })
    }
    let ((ka, va), (kb, vb)) = (parts(a), parts(b));
    if !ka.eq_ignore_ascii_case(kb) {
        return false;
    }
    let (mut x, mut y) = (va.split(','), vb.split(','));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if same_value(p.trim(), q.trim()) => {}
            _ => return false,
        }
    }
}

/// Where these lines are, one after the other, within `from..to`.
fn find_block(buf: &[String], block: &[String], from: usize, to: usize) -> Option<usize> {
    let to = to.min(buf.len());
    if block.is_empty() || from + block.len() > to {
        return None;
    }
    (from..=to - block.len()).find(|&i| block.iter().zip(&buf[i..]).all(|(a, b)| same_line(a, b)))
}

/// A section: its header, its first line, and the line after its last one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span { pub head: usize, pub first: usize, pub end: usize }

fn span_at(buf: &[String], head: usize) -> Span {
    let next = (head + 1..buf.len()).find(|&i| buf[i].starts_with('[')).unwrap_or(buf.len());
    let end = (head + 1..next).rev().find(|&i| !buf[i].is_empty()).map_or(head + 1, |i| i + 1);
    let first = (head + 1..end).find(|&i| !buf[i].is_empty()).unwrap_or(end);
    Span { head, first, end }
}

/// The first section from `from` on with this header and all of these lines. `wrap` carries on
/// from the top; `next_only` gives up unless it's the very next section.
pub fn find_section(buf: &[String], section: &[String], from: usize, wrap: bool, next_only: bool) -> Option<Span> {
    let (header, lines) = section.split_first()?;
    let from = from.min(buf.len());
    let order = (from..buf.len()).chain(0..if wrap { from } else { 0 });
    for i in order.filter(|&i| buf[i].starts_with('[')) {
        if buf[i].eq_ignore_ascii_case(header) {
            let span = span_at(buf, i);
            if lines.iter().all(|l| buf[span.first..span.end].iter().any(|b| same_line(b, l))) {
                return Some(span);
            }
        }
        if next_only {
            return None;
        }
    }
    None
}

fn insert(buf: &mut Lines, at: usize, lines: &[String]) {
    buf.splice(at..at, lines.iter().cloned());
}

fn set_value(buf: &mut Lines, span: &mut Span, line: &str) {
    let (key, value) = line.split_once('=').map_or((line.trim(), None), |(k, v)| (k.trim(), Some(v.trim())));
    let found = (span.first..span.end).find(|&i| buf[i].split('=').next().unwrap_or("").trim().eq_ignore_ascii_case(key));
    let new = match value { None => key.to_string(), Some(v) => format!("{key} = {v}") };
    match (found, value) {
        // "key =" with nothing after it takes the key out.
        (Some(i), Some("")) => { buf.remove(i); span.end -= 1; }
        (None, Some("")) => {}
        (Some(i), _) => buf[i] = new,
        (None, _) => { buf.insert(span.end, new); span.end += 1; }
    }
}

fn quote(lines: &[String]) -> String {
    let shown = lines.iter().take(2).cloned().collect::<Vec<_>>().join(" / ");
    format!("“{}{}”", readable(&shown), if lines.len() > 2 { " / …" } else { "" })
}

impl Edit {
    /// Make this edit to a file's lines. `cursor` is where the last one got to: the next search
    /// starts there, so repeated sections are taken in turn.
    pub fn apply(&self, buf: &mut Lines, cursor: &mut usize) -> Result<(), String> {
        let missing = |what: &[String]| Err(format!("{} wasn't found in {}", quote(what), self.file));
        if let Some(start) = self.start { *cursor = if start < buf.len() { start } else { 0 }; }
        else if self.times == Times::All { *cursor = 0; }
        let start = *cursor;
        let once = self.times == Times::Count(1);
        let count = match self.times { Times::Count(n) => n, _ => usize::MAX };
        let mut marks: Vec<usize> = Vec::new();
        // The nth of a list, or its last when there are fewer than there are sections.
        fn nth(all: &[Lines], n: usize) -> &[String] { all.get(n).or(all.last()).map_or(&[], |l| l.as_slice()) }

        match self.method {
            Method::CopyFile | Method::RenameFile | Method::HexEdit => {}
            Method::FileAppend => {
                let new = &self.sources[0];
                if new.first().is_some_and(|l| !l.is_empty()) && buf.last().is_some_and(|l| !l.is_empty()) { buf.push(String::new()); }
                buf.extend(new.iter().cloned());
            }
            Method::FileReplace | Method::FileInsert | Method::FileTransform => {
                // A transform is a replacement of each line by itself.
                let split = |l: &[Lines]| -> Vec<Lines> { l.iter().flatten().map(|l| vec![l.clone()]).collect() };
                let (dests, sources) = if self.method == Method::FileTransform { (split(&self.dests), split(&self.sources)) } else { (self.dests.clone(), self.sources.clone()) };
                for j in 0..dests.len().max(if self.method == Method::FileInsert { sources.len() } else { 0 }) {
                    let (old, new) = (dests.get(j).map_or(&[][..], |l| l), nth(&sources, j));
                    if old.is_empty() {
                        insert(buf, if self.after { buf.len() } else { 0 }, new);
                        continue;
                    }
                    if !once { *cursor = start; }
                    for k in 0..count {
                        let found = find_block(buf, old, *cursor, buf.len()).or_else(|| once.then(|| find_block(buf, old, 0, buf.len())).flatten());
                        let Some(at) = found else {
                            if self.ignore_errors || (k > 0 && self.times != Times::Count(count)) { break }
                            return missing(old);
                        };
                        if k == 0 { marks.push(at); }
                        if self.method == Method::FileInsert {
                            insert(buf, if self.after { at + old.len() } else { at }, new);
                            *cursor = at + old.len() + new.len();
                        } else {
                            buf.splice(at..at + old.len(), new.iter().cloned());
                            *cursor = at + new.len();
                        }
                    }
                }
            }
            Method::MultiSectionReplace => {
                for (l, pair) in self.sections.chunks(2).enumerate() {
                    let found = find_section(buf, &pair[0], *cursor, true, false)
                        .and_then(|from| Some((from, if pair[0] == pair[1] || (pair[1].len() == 1 && buf[from.head].eq_ignore_ascii_case(&pair[1][0])) { from } else { find_section(buf, &pair[1], from.end, false, false)? })));
                    let Some((from, upto)) = found else {
                        if self.ignore_errors { continue }
                        return missing(&pair[0]);
                    };
                    marks.push(from.head);
                    let new = self.sources.get(l).cloned().unwrap_or_default();
                    *cursor = from.head + new.len();
                    buf.splice(from.head..upto.end, new);
                }
            }
            _ => {
                for (l, section) in self.sections.iter().enumerate() {
                    if !once { *cursor = start; }
                    let mut changed = false;
                    for k in 0..count {
                        let Some(mut span) = find_section(buf, section, *cursor, once, self.times == Times::Group && k > 0) else {
                            // A section that's not there is as good as deleted.
                            if self.ignore_errors || self.method == Method::SectionDelete || (k > 0 && self.times != Times::Count(count)) { break }
                            return missing(section);
                        };
                        if k == 0 { marks.push(span.head); }
                        match self.edit_section(buf, &mut span, l, nth) {
                            Ok(()) => changed = true,
                            // Everywhere it fits: sections without the old lines are passed over.
                            Err(_) if self.ignore_errors || self.times == Times::All => {}
                            Err(old) => return missing(&old),
                        }
                        *cursor = span.end;
                    }
                    if self.times == Times::All && !changed && !self.ignore_errors && self.method != Method::SectionDelete {
                        return missing(nth(&self.dests, l));
                    }
                }
            }
        }
        match self.next {
            Some(0) => *cursor = start,
            Some(n) => {
                let i = if n < 0 { marks.len() as i64 + n } else { n - 1 };
                if let Some(at) = usize::try_from(i).ok().and_then(|i| marks.get(i)) { *cursor = *at; }
            }
            None => {}
        }
        Ok(())
    }

    /// Change one section that was found. The span is moved along with the change. Fails with the
    /// lines that weren't in it.
    fn edit_section(&self, buf: &mut Lines, span: &mut Span, l: usize, nth: fn(&[Lines], usize) -> &[String]) -> Result<(), Lines> {
        // One section takes every pair of old and new lines; several take one pair each.
        let single = self.sections.len() == 1;
        let pairs: Vec<usize> = if single { (0..self.dests.len().max(if self.method == Method::SectionInsert { self.sources.len() } else { 0 })).collect() } else { vec![l] };
        match self.method {
            Method::SectionAppend => {
                let new = nth(&self.sources, l);
                if new.first().is_some_and(|f| f.starts_with('[')) {
                    buf.insert(span.end, String::new());
                    span.end += 1;
                }
                insert(buf, span.end, new);
                span.end += new.len();
            }
            Method::SectionDelete => {
                let mut end = span.end;
                while end < buf.len() && buf[end].is_empty() { end += 1; }
                buf.drain(span.head..end);
                span.end = span.head;
            }
            Method::SectionModify => for line in nth(&self.sources, l).iter().filter(|s| !s.is_empty() && !s.starts_with(';')) {
                set_value(buf, span, line);
            },
            Method::SectionReplace if self.dests.is_empty() => {
                let new = &self.sources[l];
                buf.splice(span.head..span.end, new.iter().cloned());
                span.end = span.head + new.len();
            }
            Method::SectionReplace if self.sources.is_empty() => for line in pairs.iter().flat_map(|&p| nth(&self.dests, p)) {
                let at = (span.first..span.end).find(|&i| same_line(&buf[i], line)).ok_or_else(|| vec![line.clone()])?;
                buf.remove(at);
                span.end -= 1;
            },
            Method::SectionTransform => for p in pairs {
                let mut from = span.first;
                for (old, new) in nth(&self.dests, p).iter().zip(nth(&self.sources, p)) {
                    let at = (from..span.end).chain(span.first..from).find(|&i| same_line(&buf[i], old)).ok_or_else(|| vec![old.clone()])?;
                    buf[at] = new.clone();
                    from = at + 1;
                }
            },
            _ => for p in pairs {
                let (old, new) = (nth(&self.dests, p), nth(&self.sources, p));
                let inserting = self.method == Method::SectionInsert;
                let at = if old.is_empty() { if self.after { span.end } else { span.first } } else {
                    // Old lines that run on into the next sections start in this one.
                    let to = if old.iter().any(|l| l.starts_with('[')) { buf.len() } else { span.end };
                    find_block(buf, old, span.first, to).filter(|at| *at < span.end).ok_or_else(|| old.to_vec())?
                };
                if inserting {
                    insert(buf, if self.after { at + old.len() } else { at }, new);
                    span.end += new.len();
                } else {
                    buf.splice(at..at + old.len(), new.iter().cloned());
                    span.end = span.end + new.len() - old.len();
                }
            },
        }
        Ok(())
    }

    /// Write this hexedit's values into a program's bytes. Each line is an address, then values.
    pub fn apply_hex(&self, lines: &[String], bytes: &mut [u8]) -> Result<(), String> {
        for line in lines.iter().filter(|l| !l.is_empty() && !l.starts_with(';')) {
            let bad = || format!("“{}” isn't an edit Modnip can read", readable(line));
            let line = line.split(';').next().unwrap_or("").trim();
            let split = |c: char| c.is_whitespace() || matches!(c, '=' | ',' | ':');
            let (address, mut rest) = line.split_at(line.find(split).ok_or_else(bad)?);
            let at = usize::from_str_radix(address.trim_start_matches("0x"), 16).map_err(|_| bad())?;
            let mut new: Vec<u8> = Vec::new();
            loop {
                rest = rest.trim_start_matches(split);
                if rest.is_empty() { break }
                let wide = rest.starts_with("L\"");
                if let Some(text) = rest.strip_prefix(if wide { "L\"" } else { "\"" }) {
                    let end = text.find('"').unwrap_or(text.len());
                    for b in to_bytes(&text[..end]) { new.push(b); if wide { new.push(0); } }
                    rest = text.get(end + 1..).unwrap_or("");
                    continue;
                }
                let end = rest.find(split).unwrap_or(rest.len());
                let word = &rest[..end];
                rest = &rest[end..];
                let number = &word[..word.len() - word.chars().last().map_or(0, char::len_utf8)];
                let whole = |low: i64, high: i64| number.parse::<i64>().ok().filter(|n| (low..=high).contains(n)).ok_or_else(bad);
                // A small letter at the end is the kind of number; hex digits are written in capitals.
                match word.chars().last() {
                    Some('b') => new.push(whole(-128, 255)? as u8),
                    Some('w') => new.extend((whole(-32768, 65535)? as u16).to_le_bytes()),
                    Some('i') => new.extend((whole(i32::MIN.into(), u32::MAX.into())? as u32).to_le_bytes()),
                    Some('f') => new.extend(number.parse::<f32>().map_err(|_| bad())?.to_le_bytes()),
                    Some('d') => new.extend(number.parse::<f64>().map_err(|_| bad())?.to_le_bytes()),
                    _ => {
                        if word.len() % 2 != 0 || !word.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(bad()); }
                        for i in (0..word.len()).step_by(2) { new.push(u8::from_str_radix(&word[i..i + 2], 16).map_err(|_| bad())?); }
                    }
                }
            }
            let room = bytes.get_mut(at..at + new.len()).ok_or_else(|| format!("address {address} is outside {}", self.file))?;
            room.copy_from_slice(&new);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Lines { split_lines(s) }

    fn script(data: &str) -> Script {
        Script::parse(&[("script.xml".into(), format!("<script>\n{data}\n</script>").into_bytes())]).unwrap()
    }

    fn run(data: &str, file: &str) -> Result<String, String> {
        let s = script(data);
        let (mut buf, mut cursor) = (lines(file), 0);
        for e in &s.edits { e.apply(&mut buf, &mut cursor)?; }
        Ok(buf.join("\n"))
    }

    const FILE: &str = "[Good]\nnickname = a\nprice = 10.500000\n\n[Good]\nnickname = b\nprice = 20\ncombinable\n\n[Other]\nx = 1";

    #[test]
    fn lines_match_whatever_their_spacing_case_or_decimals() {
        assert!(same_line("price = 10.500000", "Price=10.5"));
        assert!(same_line("a = 1, 2.0, Foo", "a = 1,2,foo"));
        assert!(same_line("combinable", "combinable = true"));
        assert!(!same_line("a = 1, 2", "a = 1"));
        assert!(!same_line("a = -1", "a = 1"));
    }

    #[test]
    fn appends_to_files_and_sections() {
        assert_eq!(run("<data file=\"x.ini\" method=\"append\">\n<source>\n[New]\ny = 2\n</source>\n</data>", FILE).unwrap(), format!("{FILE}\n\n[New]\ny = 2"));
        let to_b = "<section>\n[Good]\nnickname = b\n</section>\n<source>\nnew = 1\n</source>\n</data>";
        let want = FILE.replace("combinable", "combinable\nnew = 1");
        assert_eq!(run(&format!("<data file=\"x.ini\" method=\"sectionappend\">\n{to_b}"), FILE).unwrap(), want);
        assert_eq!(run(&format!("<data file=\"x.ini\" method=\"append\">\n{to_b}"), FILE).unwrap(), want, "append with a section is the same");
    }

    #[test]
    fn replaces_within_a_section_only() {
        let edit = |old: &str| format!("<data file=\"x.ini\" method=\"sectionreplace\">\n<section>\n[good]\nnickname = b\n</section>\n<dest>\n{old}\n</dest>\n<source>\nprice = 5\n</source>\n</data>");
        assert_eq!(run(&edit("price = 20.0"), FILE).unwrap(), FILE.replace("price = 20", "price = 5"));
        let e = run(&edit("price = 10.5"), FILE).unwrap_err();
        assert!(e.contains("price = 10.5") && e.contains("x.ini"), "{e}");
    }

    #[test]
    fn repeats_everywhere_and_takes_sections_in_turn() {
        let all = "<data file=\"x.ini\" method=\"sectionappend\" numTimes=\"0\">\n<section>\n[Good]\n</section>\n<source>\nn = 1\n</source>\n</data>";
        assert_eq!(run(all, FILE).unwrap().matches("n = 1").count(), 2);
        let one = all.replace("numTimes=\"0\"", "");
        let out = run(&format!("{one}\n{}", one.replace("n = 1", "n = 2")), FILE).unwrap();
        assert!(out.find("n = 1").unwrap() < out.find("nickname = b").unwrap());
        assert!(out.find("n = 2").unwrap() > out.find("nickname = b").unwrap(), "the second edit goes to the next section");
    }

    #[test]
    fn deletes_modifies_and_inserts() {
        let on_b = |method: &str, rest: &str| run(&format!("<data file=\"x\" method=\"{method}\">\n<section>\n[Good]\nnickname = b\n</section>\n{rest}</data>"), FILE).unwrap();
        assert_eq!(on_b("sectiondelete", ""), "[Good]\nnickname = a\nprice = 10.500000\n\n[Other]\nx = 1");
        let changed = on_b("sectionmodify", "<source>\nprice = 7\nextra = 2\ncombinable =\n</source>\n");
        assert_eq!(changed, FILE.replace("price = 20\ncombinable", "price = 7\nextra = 2"));
        assert_eq!(on_b("sectioninsert", "<source>\nfirst = 1\n</source>\n"), FILE.replace("nickname = b", "first = 1\nnickname = b"));
    }

    #[test]
    fn options_choose_edits() {
        let s = script("<header name=\"M\">\n<options default=\"1:1\">\n<option name=\"Speed?\">\n<item id=\"4\" name=\"Normal\">\n</item>\n<item id=\"1\" name=\"Fast\">\n300\n</item>\n</option>\n</options>\n</header>\n<data file=\"a\" method=\"append\">\n<source>\nv = OPTION(1)\n</source>\n</data>\n<data file=\"a\" method=\"append\" options=\"1\">\n<source>\nb\n</source>\n</data>");
        assert_eq!(s.choices[0].items.iter().map(|i| i.id).collect::<Vec<_>>(), [4, 1]);
        let usual = BTreeMap::new();
        assert!(!s.wanted(&s.edits[0], &usual), "the first item is the usual one, and this is for the other");
        assert!(s.wanted(&s.edits[1], &usual), "no item means any item");
        let fast = BTreeMap::from([(1, 1)]);
        assert!(s.wanted(&s.edits[0], &fast));
        let mut l = s.edits[0].sources[0].clone();
        s.fill_options(&mut l, &fast).unwrap();
        assert_eq!(l, ["v = 300"]);
    }

    #[test]
    fn reads_comments_texts_and_infocards() {
        let s = script("<!-- hidden\n<data> -->\n<header name=\"Test\">\n<author>\nMe\n</author>\n<description>\nOne\n\nTwo <b>bold</b>\n</description>\n</header>\n<stringdata name=\"N\" data=\"Beam\">\n</stringdata>\n<xmldata name=\"Info\">\n<RDL><TEXT>\nTwo\nwords\n</TEXT>\n</RDL>\n</xmldata>");
        assert_eq!((s.name.as_str(), s.author.as_str(), s.description.as_str()), ("Test", "Me", "One\n\nTwo <b>bold</b>"));
        assert_eq!(s.strings["n"], "Beam");
        assert_eq!(s.infocards["info"], "<RDL><TEXT>Two words</TEXT></RDL>");
    }

    #[test]
    fn hex_edits_write_values() {
        let s = script("<data file=\"exe\\x.exe\" method=\"hexedit\">\n<source>\n2 = 0A0B 1.5f 300w\n</source>\n</data>");
        let mut bytes = vec![0u8; 12];
        s.edits[0].apply_hex(&s.edits[0].sources[0], &mut bytes).unwrap();
        assert_eq!(bytes, [0, 0, 10, 11, 0, 0, 0xC0, 0x3F, 0x2C, 1, 0, 0]);
        assert!(s.edits[0].apply_hex(&["ff = 00".into()], &mut bytes).is_err());
    }

    #[test]
    fn unpacks_the_games_ini_format() {
        let names = b"Good\0price\0name\0a b\0";
        let mut b = b"BINI\x01\0\0\0".to_vec();
        let body: Vec<u8> = [&[0, 0, 2, 0][..], &[5, 0, 2, 2], &10.5f32.to_le_bytes(), &[1], &(-3i32).to_le_bytes(), &[11, 0, 1, 3], &16u32.to_le_bytes()].concat();
        b.extend((12 + body.len() as u32).to_le_bytes());
        b.extend(&body);
        b.extend(names);
        assert_eq!(read_lines(&b).unwrap(), ["[Good]", "price = 10.5, -3", "name = a b", ""]);
        assert!(read_lines(&b[..20]).is_err());
    }
}
