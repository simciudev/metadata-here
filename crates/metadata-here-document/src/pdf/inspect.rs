//! What a PDF records about its creator, its history and its extras.

use std::collections::BTreeSet;

use lopdf::{Dictionary, Document, Object, Stream};
use metadata_here_core::{Category, Entry, xmp};

use super::objects::{self, walk};

const NAME_TREE_DEPTH: usize = 32;
const SCRIPT_PREVIEW_CHARS: usize = 160;

/// Lists everything the handler is able to remove.
pub(super) fn entries(document: &Document, bytes: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    document_info(document, &mut entries);
    fingerprint(document, &mut entries);
    xmp_packets(document, &mut entries);
    annotations(document, &mut entries);
    thumbnails(document, &mut entries);
    embedded_files(document, &mut entries);
    scripts(document, &mut entries);
    app_data(document, &mut entries);
    revisions(bytes, &mut entries);
    entries
}

fn document_info(document: &Document, entries: &mut Vec<Entry>) {
    let Ok(info) = document.trailer.get(b"Info") else { return };
    let Ok(info) = objects::resolve(document, info).as_dict() else { return };
    for (key, value) in info.iter() {
        let value = objects::text(value);
        if !value.is_empty() {
            entries.push(Entry::new("PDF", String::from_utf8_lossy(key).into_owned(), value));
        }
    }
}

fn fingerprint(document: &Document, entries: &mut Vec<Entry>) {
    let Ok(id) = document.trailer.get(b"ID") else { return };
    let value = match id {
        Object::Array(parts) => parts.iter().filter_map(|part| part.as_str().ok()).map(objects::hex).collect::<Vec<_>>().join(" "),
        other => objects::text(other),
    };
    if !value.is_empty() {
        entries.push(Entry::new("PDF", "ID", value).with_category(Category::Other));
    }
}

fn xmp_packets(document: &Document, entries: &mut Vec<Entry>) {
    let mut packets: Vec<Vec<u8>> = Vec::new();
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            if let Some(stream) = dictionary.get(b"Metadata").ok().and_then(|value| metadata_stream(document, value)) {
                packets.push(content(stream));
            }
        });
    }
    for object in document.objects.values() {
        if let Object::Stream(stream) = object
            && objects::name(&stream.dict, b"Type") == Some(b"Metadata")
        {
            packets.push(content(stream));
        }
    }
    packets.retain(|packet| !packet.is_empty());
    packets.sort();
    packets.dedup();
    for packet in &packets {
        entries.extend(xmp::entries(packet));
    }
}

fn metadata_stream<'a>(document: &'a Document, value: &'a Object) -> Option<&'a Stream> {
    match objects::resolve(document, value) {
        Object::Stream(stream) => Some(stream),
        _ => None,
    }
}

fn content(stream: &Stream) -> Vec<u8> {
    stream.decompressed_content().unwrap_or_else(|_| stream.content.clone())
}

fn annotations(document: &Document, entries: &mut Vec<Entry>) {
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            if !objects::is_metadata_annotation(dictionary) {
                return;
            }
            if let Ok(author) = dictionary.get(b"T") {
                entries.push(Entry::new("PDF-annotation", "T", objects::text(author)).with_category(Category::Author));
            }
            if let Ok(date) = dictionary.get(b"M") {
                entries.push(Entry::new("PDF-annotation", "M", objects::text(date)).with_category(Category::Time));
            }
            if let Ok(date) = dictionary.get(b"CreationDate") {
                entries.push(Entry::new("PDF-annotation", "CreationDate", objects::text(date)).with_category(Category::Time));
            }
        });
    }
}

fn thumbnails(document: &Document, entries: &mut Vec<Entry>) {
    let mut count = 0;
    let mut bytes = 0;
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            let Some(thumb) = dictionary.get(b"Thumb").ok() else { return };
            count += 1;
            bytes += match objects::resolve(document, thumb) {
                Object::Stream(stream) => stream.content.len(),
                _ => 0,
            };
        });
    }
    if count > 0 {
        let value = format!("{count} page thumbnail(s), {bytes} bytes");
        entries.push(Entry::new("PDF", "Thumb", value).with_category(Category::Thumbnail));
    }
}

fn embedded_files(document: &Document, entries: &mut Vec<Entry>) {
    let mut files = Vec::new();
    if let Ok(catalog) = document.catalog() {
        if let Ok(names) = catalog.get(b"Names") {
            if let Ok(names) = objects::resolve(document, names).as_dict() {
                if let Ok(tree) = names.get(b"EmbeddedFiles") {
                    name_tree(document, tree, 0, &mut files);
                }
            }
        }
    }
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            if !objects::is_file_attachment(dictionary) {
                return;
            }
            if let Ok(file) = dictionary.get(b"FS") {
                files.push(file.clone());
            }
        });
    }
    for file in &files {
        if let Some(entry) = file_entry(document, file) {
            entries.push(entry);
        }
    }
}

fn file_entry(document: &Document, filespec: &Object) -> Option<Entry> {
    let filespec = objects::resolve(document, filespec).as_dict().ok()?;
    let name = filespec.get(b"UF").or_else(|_| filespec.get(b"F")).map(objects::text).unwrap_or_else(|_| "unnamed".into());
    let bytes = filespec
        .get(b"EF")
        .ok()
        .and_then(|ef| objects::resolve(document, ef).as_dict().ok())
        .and_then(|ef| ef.get(b"F").ok())
        .and_then(|stream| objects::resolve(document, stream).as_stream().ok())
        .map(|stream| stream.content.len())
        .unwrap_or(0);
    let entry = Entry::binary("PDF", format!("EmbeddedFile {name}"), bytes);
    Some(entry.with_category(Category::Embedded))
}

fn name_tree(document: &Document, node: &Object, depth: usize, found: &mut Vec<Object>) {
    if depth > NAME_TREE_DEPTH {
        return;
    }
    let Ok(dictionary) = objects::resolve(document, node).as_dict() else { return };
    if let Ok(Object::Array(pairs)) = dictionary.get(b"Names") {
        found.extend(pairs.chunks(2).filter_map(|pair| pair.get(1)).cloned());
    }
    if let Ok(Object::Array(kids)) = dictionary.get(b"Kids") {
        for kid in kids {
            name_tree(document, kid, depth + 1, found);
        }
    }
}

fn scripts(document: &Document, entries: &mut Vec<Entry>) {
    let mut scripts: BTreeSet<String> = BTreeSet::new();
    if let Ok(catalog) = document.catalog() {
        if let Ok(names) = catalog.get(b"Names") {
            scripts.extend(named_scripts(document, names));
        }
        if let Ok(action) = catalog.get(b"OpenAction") {
            scripts.extend(script_of(document, action));
        }
    }
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            if objects::is_javascript(dictionary) {
                scripts.insert(preview(&code_of(document, dictionary)));
            }
        });
    }
    for script in scripts {
        entries.push(Entry::new("PDF", "JavaScript", script).with_category(Category::Embedded));
    }
}

fn named_scripts(document: &Document, names: &Object) -> Vec<String> {
    let Ok(names) = objects::resolve(document, names).as_dict() else { return Vec::new() };
    let mut actions = Vec::new();
    if let Ok(tree) = names.get(b"JavaScript") {
        name_tree(document, tree, 0, &mut actions);
    }
    actions.iter().flat_map(|action| script_of(document, action)).collect()
}

fn script_of(document: &Document, action: &Object) -> Option<String> {
    let action = objects::resolve(document, action).as_dict().ok()?;
    objects::is_javascript(action).then(|| preview(&code_of(document, action)))
}

fn code_of(document: &Document, action: &Dictionary) -> String {
    match action.get(b"JS").ok().map(|js| objects::resolve(document, js)) {
        Some(Object::Stream(stream)) => String::from_utf8_lossy(&content(stream)).into_owned(),
        Some(other) => objects::text(other),
        None => String::new(),
    }
}

fn preview(code: &str) -> String {
    let flat: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(SCRIPT_PREVIEW_CHARS) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

fn app_data(document: &Document, entries: &mut Vec<Entry>) {
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            let Ok(piece) = dictionary.get(b"PieceInfo") else { return };
            let Ok(piece) = objects::resolve(document, piece).as_dict() else { return };
            for (key, value) in piece.iter() {
                let name = format!("PieceInfo.{}", String::from_utf8_lossy(key));
                let value = objects::resolve(document, value);
                let saved = value.as_dict().ok().and_then(|dict| dict.get(b"LastModified").ok()).map(objects::text);
                entries.push(
                    Entry::new("PDF", name, saved.unwrap_or_else(|| "private application data".into())).with_category(Category::Software),
                );
            }
        });
    }
}

fn revisions(bytes: &[u8], entries: &mut Vec<Entry>) {
    let eofs = memchr::memmem::find_iter(bytes, b"%%EOF").count();
    let markers = memchr::memmem::find_iter(bytes, b"startxref").count();
    let revisions = eofs.max(markers);
    if revisions > 1 {
        let entry = Entry::new("PDF", "PreviousRevisions", revisions.to_string()).with_category(Category::Other);
        entries.push(entry);
    }
}
