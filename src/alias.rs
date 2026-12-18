//! Display names belong to live tab IDs. Never pass them to session or history code.
use super::*;

use objc2::rc::Retained;
use objc2_foundation::NSString;

fn file_name(title: &str) -> String {
    extern "C" {
        fn fp_alias_file_name(title: &NSString) -> *mut NSString;
    }
    let title = NSString::from_str(title);
    // The native editor returns a non-null NS_RETURNS_RETAINED string.
    unsafe { Retained::from_raw(fp_alias_file_name(&title)) }
        .unwrap()
        .to_string()
}

fn single_line(input: &str) -> String {
    input
        .split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn limit_alias(input: &str) -> String {
    let text = NSString::from_str(input);
    let mut end = 0;
    for _ in 0..100 {
        if end == text.length() {
            return input.into();
        }
        let range = text.rangeOfComposedCharacterSequenceAtIndex(end);
        end = range.location + range.length;
    }
    text.substringToIndex(end).to_string()
}

impl Model {
    pub(super) fn set_alias(&mut self, id: &str, input: &str) {
        if is_home(id) {
            return;
        }
        let original = single_line(&file_name(self.original(id)));
        let input = single_line(input);
        let short = limit_alias(&input);
        let name = short.trim_end();
        if name.is_empty() || input == original || name == original {
            self.aliases.remove(id);
        } else {
            self.aliases.insert(id.into(), name.into());
        }
    }

    fn original(&self, id: &str) -> &str {
        self.titles.get(id).map_or("figma-plus", String::as_str)
    }

    fn decorated_alias(&self, id: &str) -> Option<String> {
        let name = self.aliases.get(id)?;
        Some(if self.original(id).starts_with("★ ") {
            format!("★ {name}")
        } else {
            name.clone()
        })
    }

    pub(crate) fn display_title(&self, id: &str) -> String {
        self.decorated_alias(id)
            .unwrap_or_else(|| self.original(id).into())
    }

    pub(super) fn forget_tab(&mut self, id: &str) {
        self.titles.remove(id);
        self.colors.remove(id);
        self.aliases.remove(id);
    }
}

pub fn captions(tab: &Tab) -> (String, Option<String>) {
    let state = tab.app_handle().state::<State>();
    let model = state.lock().unwrap();
    let id = tab.label();
    (model.original(id).into(), model.decorated_alias(id))
}

pub fn apply(tab: &Tab, input: &str) {
    tab.app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .set_alias(tab.label(), input);
    desktop::update(tab, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_keeps_the_symbol() {
        let mut m = Model::default();
        m.set_alias("a", "draft");
        assert_eq!(crate::picker::search_row(&m, "a", "◷"), "◷  draft");
    }

    #[test]
    fn normalize_and_clear() {
        let mut m = Model::default();
        m.titles.insert("a".into(), "★ 문서 – Figma".into());
        for clear in ["", "  \t", " 문서 "] {
            m.set_alias("a", "  이름 / A  ");
            assert_eq!(m.display_title("a"), "★ 이름 / A");
            m.set_alias("a", clear);
            assert_eq!(m.display_title("a"), "★ 문서 – Figma");
        }
        m.set_alias("a", &"한".repeat(101));
        assert_eq!(m.aliases["a"], "한".repeat(100));
        m.set_alias("home-x", "ignored");
        assert!(!m.aliases.contains_key("home-x"));
    }

    #[test]
    fn alias_controls_and_spaces() {
        let mut m = Model::default();
        m.set_alias("a", "  A\n\r\t  B\u{7}C\u{2028}D  ");
        assert_eq!(m.display_title("a"), "A B C D");
        m.titles.insert("a".into(), "★ A  B – Figma".into());
        m.set_alias("a", "A\r\nB");
        assert!(!m.aliases.contains_key("a"));
    }

    #[test]
    fn alias_keeps_the_last_composed_character() {
        let mut m = Model::default();
        for last in ["👩‍💻", "e\u{301}"] {
            let expected = format!("{}{last}", "한".repeat(99));
            m.set_alias("a", &format!("{expected}X"));
            assert_eq!(m.aliases["a"], expected);
        }
    }

    #[test]
    fn alias_follows_transfer_and_title_changes_but_not_reopen() {
        let mut m = Model::default();
        m.groups.entry("x".into()).or_default().register("a");
        m.set_alias("a", "local");
        m.groups.get_mut("x").unwrap().detach("a");
        m.groups.entry("y".into()).or_default().register("a");
        m.remove_host("x");
        m.titles.insert("a".into(), "new".into());
        assert_eq!(m.display_title("a"), "local");
        assert_eq!(m.original("a"), "new");
        m.groups.get_mut("y").unwrap().detach("a");
        m.forget_tab("a");
        m.groups.get_mut("y").unwrap().register("a");
        m.titles.insert("a".into(), "new".into());
        assert_eq!(m.display_title("a"), "new");
        m.set_alias("a", "again");
        m.remove_host("y");
        assert!(m.aliases.is_empty());
    }
}
