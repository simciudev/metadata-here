//! Small helpers for walking and reading lopdf objects.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, decode_text_string};

/// Nesting deeper than this is treated as hostile and not followed.
const MAX_DEPTH: usize = 256;

/// Calls `visit` for every dictionary nested in `object`, stream dictionaries included.
pub(super) fn walk<'a>(object: &'a Object, visit: &mut impl FnMut(&'a Dictionary, Option<&'a Stream>)) {
    walk_at(object, visit, 0);
}

fn walk_at<'a>(object: &'a Object, visit: &mut impl FnMut(&'a Dictionary, Option<&'a Stream>), depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let (dictionary, stream) = match object {
        Object::Dictionary(dictionary) => (dictionary, None),
        Object::Stream(stream) => (&stream.dict, Some(stream)),
        Object::Array(items) => {
            items.iter().for_each(|item| walk_at(item, visit, depth + 1));
            return;
        }
        _ => return,
    };
    visit(dictionary, stream);
    for (_, value) in dictionary.iter() {
        walk_at(value, visit, depth + 1);
    }
}

/// Applies `edit` to every dictionary and array nested in `object`, outermost first.
pub(super) fn edit(object: &mut Object, edit: &impl Fn(&mut Object)) {
    edit_at(object, edit, 0);
}

fn edit_at(object: &mut Object, edit: &impl Fn(&mut Object), depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    edit(object);
    match object {
        Object::Dictionary(dictionary) => dictionary.iter_mut().for_each(|(_, value)| edit_at(value, edit, depth + 1)),
        Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, value)| edit_at(value, edit, depth + 1)),
        Object::Array(items) => items.iter_mut().for_each(|item| edit_at(item, edit, depth + 1)),
        _ => {}
    }
}

/// Collects every object id `object` refers to.
pub(super) fn references(object: &Object, found: &mut Vec<ObjectId>) {
    references_at(object, found, 0);
}

fn references_at(object: &Object, found: &mut Vec<ObjectId>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match object {
        Object::Reference(id) => found.push(*id),
        Object::Dictionary(dictionary) => dictionary.iter().for_each(|(_, value)| references_at(value, found, depth + 1)),
        Object::Stream(stream) => stream.dict.iter().for_each(|(_, value)| references_at(value, found, depth + 1)),
        Object::Array(items) => items.iter().for_each(|item| references_at(item, found, depth + 1)),
        _ => {}
    }
}

/// Keeps only the objects reachable from the trailer.
pub(super) fn prune(document: &mut Document) {
    let mut pending = Vec::new();
    document.trailer.iter().for_each(|(_, value)| references(value, &mut pending));
    let mut reachable = HashSet::new();
    while let Some(id) = pending.pop() {
        if !reachable.insert(id) {
            continue;
        }
        if let Some(object) = document.objects.get(&id) {
            references(object, &mut pending);
        }
    }
    document.objects.retain(|id, _| reachable.contains(id));
}

pub(super) fn resolve<'a>(document: &'a Document, object: &'a Object) -> &'a Object {
    document.dereference(object).map(|(_, target)| target).unwrap_or(object)
}

pub(super) fn name<'a>(dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a [u8]> {
    dictionary.get(key).ok()?.as_name().ok()
}

pub(super) fn is_javascript(dictionary: &Dictionary) -> bool {
    name(dictionary, b"S") == Some(b"JavaScript")
}

/// Annotations other than form widgets: a widget stores its field name in /T.
pub(super) fn is_metadata_annotation(dictionary: &Dictionary) -> bool {
    is_annotation(dictionary) && name(dictionary, b"Subtype") != Some(b"Widget")
}

pub(super) fn is_file_attachment(dictionary: &Dictionary) -> bool {
    is_annotation(dictionary) && name(dictionary, b"Subtype") == Some(b"FileAttachment")
}

fn is_annotation(dictionary: &Dictionary) -> bool {
    name(dictionary, b"Subtype").is_some() && dictionary.has(b"Rect")
}

/// Renders a PDF value as readable text, decoding PDF text strings.
pub(super) fn text(object: &Object) -> String {
    match object {
        Object::String(bytes, _) => decode_text_string(object).unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned()),
        Object::Name(name) => String::from_utf8_lossy(name).into_owned(),
        Object::Integer(value) => value.to_string(),
        Object::Real(value) => value.to_string(),
        Object::Boolean(value) => value.to_string(),
        Object::Reference((id, generation)) => format!("{id} {generation} R"),
        Object::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        Object::Dictionary(_) => "dictionary".into(),
        Object::Stream(stream) => format!("stream, {} bytes", stream.content.len()),
        Object::Null => String::new(),
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
