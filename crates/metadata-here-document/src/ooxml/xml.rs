//! Event-level rewriting of Office XML parts.

use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

/// Rewrites `input` event by event.
///
/// Everything the editor leaves alone is copied byte for byte: namespaces,
/// processing instructions, comments, whitespace and already-escaped text.
pub(crate) trait Editor {
    /// Returns false to drop the element together with everything inside it.
    fn start(&mut self, element: &[u8], attributes: &mut Attributes) -> bool;

    /// Returns replacement text for the content of `element`.
    fn text(&mut self, element: &[u8], value: &[u8]) -> Option<String>;
}

pub(crate) type XmlResult<T> = std::result::Result<T, String>;

/// One element's attributes, kept in their escaped form with their prefixes.
pub(crate) type Attributes = Vec<(Vec<u8>, Vec<u8>)>;

pub(crate) fn rewrite(input: &[u8], editor: &mut dyn Editor) -> XmlResult<Vec<u8>> {
    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::with_capacity(input.len()));
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut inside_dropped = 0usize;
    let mut buffer = Vec::new();

    loop {
        let event = match reader.read_event_into(&mut buffer) {
            Ok(Event::Eof) => break,
            Ok(event) => event,
            Err(error) => return Err(error.to_string()),
        };
        match event {
            Event::Start(element) => {
                if inside_dropped > 0 {
                    inside_dropped += 1;
                } else {
                    let name = element.name().as_ref().to_vec();
                    let mut attributes = attributes_of(&element);
                    if editor.start(&name, &mut attributes) {
                        write_start(&mut writer, &name, &attributes, false)?;
                        stack.push(name);
                    } else {
                        inside_dropped = 1;
                    }
                }
            }
            Event::Empty(element) => {
                if inside_dropped == 0 {
                    let name = element.name().as_ref().to_vec();
                    let mut attributes = attributes_of(&element);
                    if editor.start(&name, &mut attributes) {
                        write_start(&mut writer, &name, &attributes, true)?;
                    }
                }
            }
            Event::End(element) => {
                if inside_dropped > 0 {
                    inside_dropped -= 1;
                } else {
                    stack.pop();
                    writer.write_event(Event::End(element)).map_err(|error| error.to_string())?;
                }
            }
            Event::Text(text) => {
                if inside_dropped > 0 {
                    continue;
                }
                match stack.last().and_then(|element| editor.text(element, &text)) {
                    Some(replacement) => {
                        writer.write_event(Event::Text(BytesText::from_escaped(replacement))).map_err(|error| error.to_string())?
                    }
                    None => writer.write_event(Event::Text(text)).map_err(|error| error.to_string())?,
                }
            }
            other => {
                if inside_dropped == 0 {
                    writer.write_event(other).map_err(|error| error.to_string())?;
                }
            }
        }
        buffer.clear();
    }
    if !stack.is_empty() {
        return Err("the part ends before its last element is closed".into());
    }
    Ok(writer.into_inner())
}

/// Drops every `element` whose attributes satisfy `should_drop`.
pub(crate) fn drop_elements(input: &[u8], element: &[u8], should_drop: &mut dyn FnMut(&Attributes) -> bool) -> XmlResult<Vec<u8>> {
    struct Dropper<'a> {
        element: &'a [u8],
        should_drop: &'a mut dyn FnMut(&Attributes) -> bool,
    }

    impl Editor for Dropper<'_> {
        fn start(&mut self, name: &[u8], attributes: &mut Attributes) -> bool {
            !(local_name(name) == self.element && (self.should_drop)(attributes))
        }

        fn text(&mut self, _: &[u8], _: &[u8]) -> Option<String> {
            None
        }
    }

    rewrite(input, &mut Dropper { element, should_drop })
}

/// The name without its namespace prefix.
pub(crate) fn local_name(name: &[u8]) -> &[u8] {
    name.rsplit(|byte| *byte == b':').next().unwrap_or(name)
}

/// Finds an attribute by name, unescaped as written.
pub(crate) fn attribute(attributes: &Attributes, name: &[u8]) -> Option<String> {
    let (_, value) = attributes.iter().find(|(key, _)| key.eq_ignore_ascii_case(name))?;
    Some(String::from_utf8_lossy(value).into_owned())
}

fn attributes_of(element: &BytesStart<'_>) -> Attributes {
    element.attributes().flatten().map(|attribute| (attribute.key.as_ref().to_vec(), attribute.value.as_ref().to_vec())).collect()
}

fn write_start(writer: &mut Writer<Vec<u8>>, name: &[u8], attributes: &Attributes, empty: bool) -> XmlResult<()> {
    let mut element = BytesStart::new(String::from_utf8_lossy(name).into_owned());
    for (key, value) in attributes {
        element.push_attribute((key.as_slice(), value.as_slice()));
    }
    let event = if empty { Event::Empty(element) } else { Event::Start(element) };
    writer.write_event(event).map_err(|error| error.to_string())?;
    Ok(())
}
