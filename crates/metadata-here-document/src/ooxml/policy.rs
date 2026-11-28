//! What each Office part is allowed to say about the people who wrote it.

use metadata_here_core::Category;

use super::xml::{self, Attributes, Editor, XmlResult};

/// The rules that apply to one Office part.
pub(crate) struct Policy {
    pub source: &'static str,
    pub rules: &'static [Rule],
    /// Counts and drops `w:rsid*` attributes, the session ids Word stamps on edits.
    pub session_ids: bool,
}

pub(crate) enum Rule {
    /// Replaces an attribute value, or removes the attribute when there is no replacement.
    Attribute { element: &'static str, attribute: &'static str, replacement: Option<&'static str>, category: Category },
    /// Replaces the text content of an element.
    Text { element: &'static str, replacement: &'static str, category: Category },
    /// Drops an element with everything inside it.
    Element { element: &'static str, category: Category },
    /// Rewrites an attribute when the element's attributes satisfy a condition.
    AttributeIf {
        element: &'static str,
        attribute: &'static str,
        condition: fn(&Attributes) -> bool,
        replacement: &'static str,
        category: Category,
    },
}

pub(crate) struct Finding {
    pub name: String,
    pub value: String,
    pub category: Category,
}

#[derive(Default)]
pub(crate) struct Outcome {
    pub findings: Vec<Finding>,
    pub session_ids: usize,
}

impl Outcome {
    pub(crate) fn is_clean(&self) -> bool {
        self.findings.is_empty() && self.session_ids == 0
    }
}

/// The policy for a part, or none when the part carries no metadata of ours.
pub(crate) fn for_part(part: &str) -> Option<&'static Policy> {
    if part.ends_with(".rels") {
        return Some(&RELATIONSHIPS);
    }
    if part == "word/settings.xml" {
        return Some(&WORD_SETTINGS);
    }
    if part == "word/people.xml" || part.starts_with("word/comments") {
        return Some(&WORD_COMMENTS);
    }
    if part.starts_with("word/") && part.ends_with(".xml") {
        return Some(&WORD);
    }
    if part.starts_with("xl/comments") {
        return Some(&XLSX_COMMENTS);
    }
    if part == "xl/persons/person.xml" {
        return Some(&XLSX_PERSONS);
    }
    if part.starts_with("xl/threadedComments/") {
        return Some(&XLSX_THREADED_COMMENTS);
    }
    if part == "xl/workbook.xml" {
        return Some(&XLSX_WORKBOOK);
    }
    if part == "ppt/commentAuthors.xml" {
        return Some(&PPT_COMMENT_AUTHORS);
    }
    if part == "ppt/authors.xml" {
        return Some(&PPT_AUTHORS);
    }
    if part.starts_with("ppt/comments/") {
        return Some(&PPT_COMMENTS);
    }
    None
}

/// Runs a policy over one part and returns the rewritten bytes with what it found.
pub(crate) fn apply(policy: &'static Policy, part: &[u8]) -> XmlResult<(Vec<u8>, Outcome)> {
    let mut writer = Writer { policy, outcome: Outcome::default() };
    let rewritten = xml::rewrite(part, &mut writer)?;
    Ok((rewritten, writer.outcome))
}

struct Writer {
    policy: &'static Policy,
    outcome: Outcome,
}

impl Writer {
    fn report(&mut self, name: String, value: String, category: Category) {
        if value.trim().is_empty() {
            return;
        }
        self.outcome.findings.push(Finding { name, value, category });
    }
}

impl Editor for Writer {
    fn start(&mut self, element: &[u8], attributes: &mut Attributes) -> bool {
        let local = xml::local_name(element);
        let label = String::from_utf8_lossy(element).into_owned();
        for rule in self.policy.rules {
            if let Rule::Element { element: name, category } = rule
                && matches(local, name.as_bytes())
            {
                let value = attributes.first().map(|(_, value)| String::from_utf8_lossy(value).into_owned());
                self.report(label, value.unwrap_or_default(), *category);
                return false;
            }
        }
        let forced = self.policy.rules.iter().find_map(|rule| match rule {
            Rule::AttributeIf { element: name, attribute, condition, replacement, category }
                if matches(local, name.as_bytes()) && condition(attributes) =>
            {
                Some((*attribute, *replacement, *category))
            }
            _ => None,
        });
        if self.policy.session_ids {
            let before = attributes.len();
            attributes.retain(|(key, _)| !xml::local_name(key).starts_with(b"rsid"));
            self.outcome.session_ids += before - attributes.len();
            if local == b"rsids" {
                self.outcome.session_ids += 1;
                return false;
            }
        }
        let mut kept = Vec::with_capacity(attributes.len());
        for (key, value) in attributes.drain(..) {
            let Some((replacement, category)) = self.attribute_action(xml::local_name(&key), local, forced) else {
                kept.push((key, value));
                continue;
            };
            let name = format!("{label}@{}", String::from_utf8_lossy(&key));
            match replacement {
                Some(replacement) if value.as_slice() == replacement.as_bytes() => kept.push((key, value)),
                Some(replacement) => {
                    self.report(name, String::from_utf8_lossy(&value).into_owned(), category);
                    kept.push((key, replacement.as_bytes().to_vec()));
                }
                None => self.report(name, String::from_utf8_lossy(&value).into_owned(), category),
            }
        }
        *attributes = kept;
        true
    }

    fn text(&mut self, element: &[u8], value: &[u8]) -> Option<String> {
        let local = xml::local_name(element);
        let (replacement, category) = self.policy.rules.iter().find_map(|rule| match rule {
            Rule::Text { element: name, replacement, category } if matches(local, name.as_bytes()) => Some((*replacement, *category)),
            _ => None,
        })?;
        let current = String::from_utf8_lossy(value);
        if current.trim() == replacement {
            return None;
        }
        let label = String::from_utf8_lossy(element).into_owned();
        self.report(label, current.into_owned(), category);
        Some(replacement.to_string())
    }
}

impl Writer {
    fn attribute_action(
        &self,
        attribute: &[u8],
        element: &[u8],
        forced: Option<(&'static str, &'static str, Category)>,
    ) -> Option<(Option<&'static str>, Category)> {
        if let Some((name, replacement, category)) = forced
            && attribute == name.as_bytes()
        {
            return Some((Some(replacement), category));
        }
        self.policy.rules.iter().find_map(|rule| match rule {
            Rule::Attribute { element: name, attribute: key, replacement, category }
                if matches(element, name.as_bytes()) && matches(attribute, key.as_bytes()) =>
            {
                Some((*replacement, *category))
            }
            _ => None,
        })
    }
}

fn matches(name: &[u8], pattern: &[u8]) -> bool {
    pattern == b"*" || name == pattern
}

/// True when a relationship points at a path on someone's own computer.
fn leaked_path(attributes: &Attributes) -> bool {
    let Some(target) = xml::attribute(attributes, b"Target") else { return false };
    let trimmed = target.trim();
    if trimmed.eq_ignore_ascii_case("file:///") || trimmed.eq_ignore_ascii_case("file://") {
        return false;
    }
    let external = xml::attribute(attributes, b"TargetMode").is_some_and(|mode| mode.eq_ignore_ascii_case("external"));
    let windows = trimmed.as_bytes().get(1) == Some(&b':') && matches!(trimmed.as_bytes().get(2), Some(b'\\') | Some(b'/'));
    let unc = trimmed.starts_with(r"\\");
    let file_scheme = trimmed.to_ascii_lowercase().starts_with("file:");
    file_scheme || windows || unc || (external && trimmed.starts_with('/'))
}

const WORD_AUTHOR_RULES: &[Rule] = &[
    Rule::Attribute { element: "*", attribute: "author", replacement: Some("Author"), category: Category::Author },
    Rule::Attribute { element: "*", attribute: "initials", replacement: Some("A"), category: Category::Author },
    Rule::Attribute { element: "*", attribute: "date", replacement: None, category: Category::Time },
    Rule::Attribute { element: "*", attribute: "dateUtc", replacement: None, category: Category::Time },
];

static WORD: Policy = Policy { source: "OOXML-revisions", rules: WORD_AUTHOR_RULES, session_ids: true };

static WORD_COMMENTS: Policy = Policy { source: "OOXML-comments", rules: WORD_AUTHOR_RULES, session_ids: false };

static WORD_SETTINGS: Policy = Policy {
    source: "OOXML-paths",
    session_ids: true,
    rules: &[
        Rule::Attribute { element: "*", attribute: "author", replacement: Some("Author"), category: Category::Author },
        Rule::Attribute { element: "*", attribute: "initials", replacement: Some("A"), category: Category::Author },
        Rule::Attribute { element: "*", attribute: "date", replacement: None, category: Category::Time },
        Rule::Attribute { element: "*", attribute: "dateUtc", replacement: None, category: Category::Time },
        Rule::Element { element: "rsids", category: Category::Other },
        Rule::Element { element: "attachedTemplate", category: Category::Author },
    ],
};

static XLSX_COMMENTS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[Rule::Text { element: "author", replacement: "Author", category: Category::Author }],
};

static XLSX_PERSONS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[
        Rule::Attribute { element: "*", attribute: "displayName", replacement: Some("Author"), category: Category::Author },
        Rule::Attribute { element: "*", attribute: "userId", replacement: Some("Author"), category: Category::Author },
    ],
};

static XLSX_THREADED_COMMENTS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[Rule::Attribute { element: "*", attribute: "dT", replacement: None, category: Category::Time }],
};

static XLSX_WORKBOOK: Policy =
    Policy { source: "OOXML-paths", session_ids: false, rules: &[Rule::Element { element: "absPath", category: Category::Author }] };

static PPT_COMMENT_AUTHORS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[
        Rule::Attribute { element: "*", attribute: "name", replacement: Some("Author"), category: Category::Author },
        Rule::Attribute { element: "*", attribute: "initials", replacement: Some("A"), category: Category::Author },
    ],
};

static PPT_AUTHORS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[
        Rule::Attribute { element: "*", attribute: "name", replacement: Some("Author"), category: Category::Author },
        Rule::Attribute { element: "*", attribute: "userId", replacement: Some("Author"), category: Category::Author },
    ],
};

static PPT_COMMENTS: Policy = Policy {
    source: "OOXML-comments",
    session_ids: false,
    rules: &[Rule::Attribute { element: "*", attribute: "dt", replacement: None, category: Category::Time }],
};

/// Links keep their place in the document but forget where they pointed.
static RELATIONSHIPS: Policy = Policy {
    source: "OOXML-paths",
    session_ids: false,
    rules: &[Rule::AttributeIf {
        element: "Relationship",
        attribute: "Target",
        condition: leaked_path,
        replacement: "file:///",
        category: Category::Author,
    }],
};
