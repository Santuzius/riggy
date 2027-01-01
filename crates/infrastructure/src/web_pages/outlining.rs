//! Makes the list of what is on a page from the tree that browsers keep for assistive technology. It has the names and roles a user of a screen reader hears, also within web components.

use std::collections::{HashMap, HashSet};

use riggy_domain::outline::Item;
use serde_json::Value;

use super::tab::{Element, Frame, text};

/// What can be used, and what it is called; some are names of Chromium's own.
const USABLE: [(&str, &str); 28] = [
    ("button", "button"),
    ("link", "link"),
    ("textbox", "textbox"),
    ("searchbox", "searchbox"),
    ("combobox", "combobox"),
    ("listbox", "listbox"),
    ("checkbox", "checkbox"),
    ("radio", "radio"),
    ("switch", "switch"),
    ("slider", "slider"),
    ("spinbutton", "spinbutton"),
    ("tab", "tab"),
    ("menuitem", "menuitem"),
    ("menuitemcheckbox", "menuitemcheckbox"),
    ("menuitemradio", "menuitemradio"),
    ("option", "option"),
    ("treeitem", "treeitem"),
    ("DisclosureTriangle", "button"),
    ("DisclosureTriangleGrouped", "button"),
    ("PopUpButton", "button"),
    ("ToggleButton", "button"),
    ("TextFieldWithComboBox", "combobox"),
    ("ComboBoxSelect", "combobox"),
    ("Date", "date"),
    ("DateTime", "date and time"),
    ("InputTime", "time"),
    ("ColorWell", "color"),
    ("PdfRoot", "document"),
];
/// Groups worth a line if they have a name, or in any case if the flag is set.
const GROUPS: [(&str, bool); 11] = [
    ("dialog", true),
    ("alertdialog", true),
    ("group", false),
    ("radiogroup", false),
    ("form", false),
    ("menu", true),
    ("toolbar", false),
    ("tablist", false),
    ("tabpanel", false),
    ("tree", false),
    ("navigation", false),
];
/// Within a line of text.
const INLINE: [&str; 14] = [
    "strong",
    "emphasis",
    "code",
    "mark",
    "time",
    "subscript",
    "superscript",
    "insertion",
    "deletion",
    "abbr",
    "Abbr",
    "RubyAnnotation",
    "LabelText",
    "generic",
];
/// More choices than these are only counted.
const CHOICES: usize = 12;

/// A document with its tree.
pub(super) struct Document {
    pub frame: Frame,
    nodes: HashMap<String, Node>,
    root: String,
    /// What can be clicked although the tree does not say so, with its role, its name and maybe what is in it.
    clickable: HashMap<i64, (String, String, Option<String>)>,
}

struct Node {
    is_ignored: bool,
    role: String,
    name: String,
    value: Option<String>,
    states: Vec<&'static str>,
    /// Where a link leads.
    address: Option<String>,
    element: Option<i64>,
    inside: Vec<String>,
}

impl Document {
    /// From the browser's answer to `Accessibility.getFullAXTree`.
    pub fn new(frame: Frame, tree: &Value, clickable: Vec<(Element, Value)>) -> Self {
        let nodes = tree["nodes"].as_array();
        let root = nodes.and_then(|nodes| nodes.first());
        let root = root.map(|root| text(&root["nodeId"])).unwrap_or_default();
        let nodes = nodes.into_iter().flatten();
        let nodes = nodes
            .map(|node| (text(&node["nodeId"]), Node::new(node)))
            .collect();
        let clickable = clickable.into_iter().map(|(element, about)| {
            let inner = about[2].as_str().map(Into::into);
            (element.node, (text(&about[0]), text(&about[1]), inner))
        });
        Self {
            frame,
            nodes,
            root,
            clickable: clickable.collect(),
        }
    }
}

impl Node {
    fn new(node: &Value) -> Self {
        let plain = |value: &Value| match &value["value"] {
            // Signs of a website's own font for symbols say nothing.
            Value::String(text) => text.replace(|c| ('\u{e000}'..='\u{f8ff}').contains(&c), ""),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let role = text(&node["role"]["value"]);
        let inside = node["childIds"].as_array().into_iter().flatten();
        Self {
            is_ignored: node["ignored"] == true,
            role: role.clone(),
            name: match plain(&node["name"]) {
                // The spaces belong to the sentence.
                name if role == "StaticText" => name,
                name => name.trim().into(),
            },
            value: node.get("value").map(plain),
            states: states(&node["properties"]),
            address: address(&node["properties"]),
            element: node["backendDOMNodeId"].as_i64(),
            inside: inside.map(text).collect(),
        }
    }
}

fn address(properties: &Value) -> Option<String> {
    let mut properties = properties.as_array()?.iter();
    let address = properties.find(|property| property["name"] == "url")?;
    Some(text(&address["value"]["value"])).filter(|address| !address.is_empty())
}

fn states(properties: &Value) -> Vec<&'static str> {
    let mut states = Vec::new();
    for property in properties.as_array().into_iter().flatten() {
        let value = &property["value"]["value"];
        let is = |wanted: &str| value == wanted || (wanted == "true" && *value == true);
        states.extend(match property["name"].as_str().unwrap_or_default() {
            "checked" if is("true") => Some("checked"),
            "checked" if is("mixed") => Some("partly checked"),
            "pressed" if is("true") => Some("pressed"),
            "disabled" if is("true") => Some("disabled"),
            "readonly" if is("true") => Some("read-only"),
            "required" if is("true") => Some("required"),
            "invalid" if is("true") => Some("invalid"),
            "selected" if is("true") => Some("selected"),
            "expanded" if is("true") => Some("open"),
            _ => None,
        });
    }
    states
}

/// Goes through the documents of a page and gathers their items.
pub(super) struct Outliner<'a> {
    /// The documents in frames, by the element that holds each: its session and number.
    inner: HashMap<(String, i64), &'a Document>,
    items: Vec<(Item, Option<Element>)>,
    /// Text that goes on.
    text: String,
    text_element: Option<Element>,
    /// What the text belongs to, such as an alert.
    text_role: &'static str,
}

impl<'a> Outliner<'a> {
    /// The items of a page and what each stands for. None of them has a mark yet; what can be used has a role that is not of text.
    pub fn outlined(
        page: &'a Document,
        inner: HashMap<(String, i64), &'a Document>,
    ) -> Vec<(Item, Option<Element>)> {
        let mut outliner = Self {
            inner,
            items: Vec::new(),
            text: String::new(),
            text_element: None,
            text_role: "text",
        };
        outliner.document(page, 0);
        outliner.end_text(0);
        without_labels(outliner.items)
    }

    fn document(&mut self, document: &Document, depth: usize) {
        self.node(document, &document.root, depth, &mut HashSet::new());
    }

    fn node(&mut self, document: &Document, id: &str, depth: usize, seen: &mut HashSet<String>) {
        let Some(node) = document.nodes.get(id) else {
            return;
        };
        if !seen.insert(id.into()) {
            return;
        }
        let element = node.element.map(|node| Element {
            frame: document.frame.clone(),
            node,
        });
        let clickable = node
            .element
            .and_then(|element| document.clickable.get(&element));
        let usable = USABLE
            .iter()
            .find(|(role, _)| *role == node.role && !node.is_ignored);
        if let Some((_, role)) = usable {
            self.end_text(depth);
            self.usable(document, node, role, element, depth);
            // What is in it is in its name, but there may be more to use.
            let has_own = !matches!(
                *role,
                "combobox"
                    | "textbox"
                    | "searchbox"
                    | "spinbutton"
                    | "slider"
                    | "date"
                    | "date and time"
                    | "time"
                    | "color"
            );
            if has_own {
                self.silent(document, node, depth, seen);
            }
            return;
        }
        if let Some((role, name, value)) = clickable {
            self.end_text(depth);
            let item = Item {
                depth,
                role: if role == "field" {
                    "textbox"
                } else {
                    "clickable"
                }
                .into(),
                name: name.clone(),
                value: value.clone().filter(|value| !value.is_empty()),
                ..Item::default()
            };
            self.items.push((item, element));
            self.silent(document, node, depth, seen);
            return;
        }
        if node.is_ignored {
            return self.inside(document, node, depth, seen);
        }
        match node.role.as_str() {
            "StaticText" => {
                if self.text.is_empty() {
                    self.text_element = element;
                }
                self.text += &node.name;
            }
            "InlineTextBox" | "ListMarker" | "MenuListPopup" => {}
            "LineBreak" => self.text.push(' '),
            "Iframe" | "IframePresentational" => {
                self.end_text(depth);
                let key = node
                    .element
                    .map(|element| (document.frame.session.clone(), element));
                if let Some(inner) = key.and_then(|key| self.inner.remove(&key)) {
                    self.document(inner, depth);
                    self.end_text(depth);
                }
            }
            "heading" => {
                self.end_text(depth);
                let item = Item {
                    depth,
                    role: "heading".into(),
                    name: node.name.clone(),
                    ..Item::default()
                };
                self.items.push((item, element));
                self.silent(document, node, depth, seen);
            }
            "image" | "img" => {
                self.end_text(depth);
                if !node.name.trim().is_empty() {
                    let item = Item {
                        depth,
                        role: "image".into(),
                        name: node.name.clone(),
                        ..Item::default()
                    };
                    self.items.push((item, element));
                }
            }
            role @ ("alert" | "status") => {
                self.end_text(depth);
                let before = self.text_role;
                self.text_role = if role == "alert" { "alert" } else { "status" };
                self.inside(document, node, depth, seen);
                self.end_text(depth);
                self.text_role = before;
            }
            "cell" | "gridcell" | "columnheader" | "rowheader" => {
                if !self.text.is_empty() {
                    self.text += " | ";
                }
                self.inside(document, node, depth, seen);
            }
            role if INLINE.contains(&role) => self.inside(document, node, depth, seen),
            role => {
                self.end_text(depth);
                let group = GROUPS.iter().find(|(name, _)| *name == role);
                let group = group.filter(|(_, always)| *always || !node.name.trim().is_empty());
                let depth = match group {
                    Some(_) => {
                        let item = Item {
                            depth,
                            role: role.into(),
                            name: node.name.clone(),
                            holds: true,
                            ..Item::default()
                        };
                        self.items.push((item, element));
                        depth + 1
                    }
                    None => depth,
                };
                self.inside(document, node, depth, seen);
                self.end_text(depth);
            }
        }
    }

    fn inside(
        &mut self,
        document: &Document,
        node: &Node,
        depth: usize,
        seen: &mut HashSet<String>,
    ) {
        for id in &node.inside {
            self.node(document, id, depth, seen);
        }
    }

    /// Only what can be used in there, since its text is told already. A link that is the whole of an entry is none of its own.
    fn silent(
        &mut self,
        document: &Document,
        node: &Node,
        depth: usize,
        seen: &mut HashSet<String>,
    ) {
        let before = self.items.len();
        let name = self.items.last().map(|(item, _)| item.name.clone());
        self.inside(document, node, depth, seen);
        self.end_text(depth);
        let mut at = 0;
        self.items.retain(|(item, _)| {
            at += 1;
            at <= before || (is_usable(&item.role) && Some(&item.name) != name.as_ref())
        });
    }

    fn usable(
        &mut self,
        document: &Document,
        node: &Node,
        role: &str,
        element: Option<Element>,
        depth: usize,
    ) {
        let mut item = Item {
            depth,
            role: role.into(),
            name: node.name.clone(),
            value: node.value.clone().filter(|value| !value.is_empty()),
            states: node.states.clone(),
            ..Item::default()
        };
        match role {
            "combobox" => {
                let mut choices = Vec::new();
                gather(document, node, &["option"], &mut |choice| {
                    choices.push(choice.name.clone())
                });
                if choices.len() <= CHOICES {
                    item.choices = choices;
                } else {
                    item.choices = vec![format!("{} to choose from", choices.len())];
                }
            }
            // The browser tells only its parts.
            "date" | "time" | "date and time" => {
                let mut is_empty = true;
                gather(document, node, &["spinbutton"], &mut |part| {
                    is_empty &= part.value.as_deref().is_none_or(|value| value == "0");
                });
                let mut parts = String::new();
                gather(document, node, &["StaticText"], &mut |part| {
                    parts += &part.name
                });
                item.value = (!is_empty && !parts.is_empty()).then_some(parts);
            }
            "checkbox" | "radio" | "switch" | "button" | "link" => {
                // Only the name of the value, which says nothing; a field for files tells the file.
                item.value = item.value.filter(|_| role == "button");
                // A link that is only a picture without a name.
                if role == "link" && item.name.trim().is_empty() {
                    item.value = node.address.clone();
                }
            }
            _ => {}
        }
        self.items.push((item, element));
    }

    fn end_text(&mut self, depth: usize) {
        let text = std::mem::take(&mut self.text);
        let element = self.text_element.take();
        let words: Vec<_> = text.split_whitespace().collect();
        // Lone signs between links and the like.
        if words.join("").chars().any(char::is_alphanumeric) {
            let item = Item {
                depth,
                role: self.text_role.into(),
                name: words.join(" "),
                ..Item::default()
            };
            self.items.push((item, element));
        }
    }
}

pub(super) fn is_usable(role: &str) -> bool {
    role == "clickable" || USABLE.iter().any(|(_, usable)| *usable == role)
}

/// Hands everything with one of these roles in a part of the tree to `take`.
fn gather(document: &Document, node: &Node, roles: &[&str], take: &mut impl FnMut(&Node)) {
    for inner in node.inside.iter().filter_map(|id| document.nodes.get(id)) {
        if roles.contains(&inner.role.as_str()) {
            take(inner);
        } else {
            gather(document, inner, roles, take);
        }
    }
}

/// Leaves out texts that only repeat the name of the field next to them.
fn without_labels(items: Vec<(Item, Option<Element>)>) -> Vec<(Item, Option<Element>)> {
    let bare = |name: &str| name.trim().trim_end_matches([':', '*', ' ']).to_lowercase();
    let repeats = |at: usize| {
        let (item, _) = &items[at];
        let is_name = |other: Option<&(Item, Option<Element>)>| {
            other.is_some_and(|(other, _)| {
                is_usable(&other.role) && bare(&other.name) == bare(&item.name)
            })
        };
        item.role == "text"
            && (is_name(at.checked_sub(1).and_then(|at| items.get(at)))
                || is_name(items.get(at + 1)))
    };
    let repeated: Vec<_> = (0..items.len()).map(repeats).collect();
    let items = items.into_iter().zip(repeated);
    items
        .filter(|(_, repeats)| !repeats)
        .map(|(item, _)| item)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn document(nodes: &[Value], clickable: Vec<(Element, Value)>) -> Document {
        Document::new(frame(), &json!({ "nodes": nodes }), clickable)
    }

    fn frame() -> Frame {
        Frame {
            session: "s".into(),
            id: "f".into(),
            address: String::new(),
        }
    }

    fn node(id: u32, role: &str, name: &str, inside: &[u32]) -> Value {
        let inside: Vec<_> = inside.iter().map(u32::to_string).collect();
        json!({ "nodeId": id.to_string(), "ignored": role == "none", "role": { "value": role }, "name": { "value": name }, "childIds": inside, "backendDOMNodeId": id })
    }

    fn lines(items: &[(Item, Option<Element>)]) -> Vec<String> {
        items.iter().map(|(item, _)| item.line()).collect()
    }

    #[test]
    fn texts_are_whole_and_labels_are_not_told_twice() {
        let page = document(
            &[
                node(1, "RootWebArea", "Page", &[2, 5, 9]),
                node(2, "paragraph", "", &[3, 4]),
                node(3, "StaticText", "Some ", &[]),
                node(4, "strong", "", &[10]),
                node(10, "StaticText", "text", &[]),
                node(5, "LabelText", "", &[6, 7]),
                node(6, "StaticText", "Name: ", &[]),
                node(7, "textbox", "Name:", &[]),
                node(9, "none", "", &[11]),
                node(11, "StaticText", "Press here", &[]),
            ],
            vec![(
                Element {
                    frame: frame(),
                    node: 9,
                },
                json!(["clickable", "Press here", null]),
            )],
        );
        let items = Outliner::outlined(&page, HashMap::new());
        assert_eq!(
            lines(&items),
            [
                "text \"Some text\"",
                "textbox \"Name:\"",
                "clickable \"Press here\""
            ]
        );
        assert_eq!(items[2].1.as_ref().unwrap().node, 9);
    }

    #[test]
    fn frames_stand_where_they_are_on_the_page() {
        let page = document(
            &[
                node(1, "RootWebArea", "Page", &[2, 3]),
                node(2, "Iframe", "", &[]),
                node(3, "button", "Last", &[]),
            ],
            Vec::new(),
        );
        let inner = document(
            &[
                node(1, "RootWebArea", "Inner", &[2]),
                node(2, "button", "First", &[]),
            ],
            Vec::new(),
        );
        let items = Outliner::outlined(&page, HashMap::from([(("s".into(), 2), &inner)]));
        assert_eq!(lines(&items), ["button \"First\"", "button \"Last\""]);
    }

    #[test]
    fn a_list_tells_its_choices() {
        let mut list = node(2, "combobox", "Country", &[3]);
        list["value"] = json!({ "value": "France" });
        let page = document(
            &[
                node(1, "RootWebArea", "", &[2]),
                list,
                node(3, "MenuListPopup", "", &[4, 5]),
                node(4, "option", "Germany", &[]),
                node(5, "option", "France", &[]),
            ],
            Vec::new(),
        );
        let items = Outliner::outlined(&page, HashMap::new());
        assert_eq!(
            lines(&items),
            ["combobox \"Country\" = \"France\" (Germany | France)"]
        );
    }
}
