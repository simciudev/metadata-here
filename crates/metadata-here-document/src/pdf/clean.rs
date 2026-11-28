//! Rewrites a PDF without its metadata, as a single fresh revision.

use std::collections::HashSet;
use std::io::Write;

use lopdf::xref::XrefType;
use lopdf::{Dictionary, Document, Object, ObjectId};
use metadata_here_core::{Error, Result, Sanitized};

use super::objects::{self, edit, walk};

pub(super) fn sanitize(mut document: Document, out: &mut dyn Write) -> Result<Sanitized> {
    let removable = removable_objects(&document);
    let scripted = removable
        .iter()
        .any(|id| matches!(document.objects.get(id), Some(Object::Dictionary(dictionary)) if objects::is_javascript(dictionary)));
    clear_trailer(&mut document.trailer);
    for id in removable {
        document.delete_object(id);
    }
    for object in document.objects.values_mut() {
        edit(object, &strip_dictionary);
    }
    for id in names_dictionaries(&document) {
        if let Some(Object::Dictionary(names)) = document.objects.get_mut(&id) {
            strip_names(names);
        }
    }
    objects::prune(&mut document);
    document.reference_table.cross_reference_type = XrefType::CrossReferenceTable;
    let mut writer = out;
    document.save_to(&mut writer).map_err(|error| Error::External { tool: "lopdf", reason: error.to_string() })?;
    let notes = if scripted {
        vec!["Scripts were removed, so links and page actions that ran them no longer work".to_string()]
    } else {
        Vec::new()
    };
    Ok(Sanitized { notes, ..Default::default() })
}

/// Collects the objects that only exist to carry metadata or carried scripts.
fn removable_objects(document: &Document) -> Vec<ObjectId> {
    document
        .objects
        .iter()
        .filter(|(_, object)| match object {
            Object::Dictionary(dictionary) => objects::is_file_attachment(dictionary) || objects::is_javascript(dictionary),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect()
}

fn names_dictionaries(document: &Document) -> Vec<ObjectId> {
    let mut ids = HashSet::new();
    for object in document.objects.values() {
        walk(object, &mut |dictionary, _| {
            if let Ok(Object::Reference(id)) = dictionary.get(b"Names") {
                ids.insert(*id);
            }
        });
    }
    ids.into_iter().collect()
}

fn strip_dictionary(object: &mut Object) {
    let dictionary = match object {
        Object::Dictionary(dictionary) => dictionary,
        Object::Stream(stream) => &mut stream.dict,
        _ => return,
    };
    dictionary.remove(b"PieceInfo");
    dictionary.remove(b"Metadata");
    dictionary.remove(b"Thumb");
    if objects::is_metadata_annotation(dictionary) {
        dictionary.remove(b"T");
        dictionary.remove(b"M");
        dictionary.remove(b"CreationDate");
    }
    remove_inline_script(dictionary, b"OpenAction");
    remove_inline_script(dictionary, b"AA");
    if let Ok(Object::Dictionary(names)) = dictionary.get_mut(b"Names") {
        strip_names(names);
    }
}

fn strip_names(names: &mut Dictionary) {
    names.remove(b"EmbeddedFiles");
    names.remove(b"JavaScript");
}

fn remove_inline_script(dictionary: &mut Dictionary, key: &[u8]) {
    match dictionary.get_mut(key) {
        Ok(Object::Dictionary(action)) if objects::is_javascript(action) => {
            dictionary.remove(key);
        }
        Ok(Object::Dictionary(actions)) => {
            let scripted: Vec<Vec<u8>> = actions
                .iter()
                .filter(|(_, value)| matches!(value, Object::Dictionary(action) if objects::is_javascript(action)))
                .map(|(name, _)| name.clone())
                .collect();
            for name in scripted {
                actions.remove(&name);
            }
        }
        _ => {}
    }
}

fn clear_trailer(trailer: &mut Dictionary) {
    for key in [b"Info".as_slice(), b"ID", b"Encrypt", b"Prev", b"XRefStm", b"Type", b"W", b"Index", b"Filter", b"DecodeParms", b"Length"] {
        trailer.remove(key);
    }
}
