use super::*;
use std::collections::HashSet;

impl Group {
    pub(super) fn click(&mut self, op: &str, key: &str, pins: &HashSet<String>) {
        let eligible =
            |id: &str| !is_home(id) && !pins.contains(id) && self.order.iter().any(|k| k == id);
        match op {
            "shift" if eligible(key) => {
                if self.selection.is_empty() && eligible(&self.active) {
                    self.selection.insert(self.active.clone());
                }
                if !self.selection.remove(key) {
                    self.selection.insert(key.into());
                }
            }
            "context" if self.selection.contains(key) => (),
            _ => self.selection.clear(),
        }
    }

    pub(super) fn group_selection(&mut self, key: &str, target: Option<&str>, ko: bool) -> String {
        let keys: Vec<_> = self
            .order
            .iter()
            .filter(|k| *k == key || self.selection.contains(*k))
            .cloned()
            .collect();
        let id = if let Some(id) = target {
            if self.info(id).is_none() {
                return String::new();
            }
            id.to_owned()
        } else {
            for k in &keys {
                self.leave(k);
            }
            self.new_set(&keys[0], ko)
        };
        for k in keys.iter().skip(usize::from(target.is_none())) {
            self.append(k, &id);
        }
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Group {
        let mut g = Group::default();
        for key in ["home-w", "pin", "a", "b", "c", "d"] {
            g.register(key);
        }
        g.select("a");
        g
    }
    #[test]
    fn click_toggle_and_clear() {
        let mut g = fixture();
        let pins = HashSet::from(["pin".into()]);
        g.click("shift", "c", &pins);
        g.click("context", "a", &pins);
        assert_eq!(g.selection, HashSet::from(["a".into(), "c".into()]));
        g.click("shift", "a", &pins);
        assert_eq!(g.selection, HashSet::from(["c".into()]));
        g.click("context", "b", &pins);
        assert!(g.selection.is_empty());
        for key in ["home-w", "pin"] {
            g.select(key);
            g.click("shift", "b", &pins);
            assert_eq!(g.selection, HashSet::from(["b".into()]));
            g.click("clear", "", &pins);
            assert!(g.selection.is_empty());
            g.click("shift", key, &pins);
            assert!(g.selection.is_empty());
        }
    }
    #[test]
    fn header_press_excludes_hidden_tabs_from_next_group() {
        let mut g = fixture();
        let pins = HashSet::new();
        let original = g.new_set("a", false);
        g.click("shift", "c", &pins);
        g.select("c");
        assert!(g.selection.contains("a"));
        g.click("clear", "", &pins);
        g.sets[0].expanded = false;
        g.click("context", "c", &pins);
        let next = g.group_selection("c", None, false);
        assert_eq!(g.members["a"], original);
        assert_eq!(g.members["c"], next);
    }

    #[test]
    fn ordered_group_actions_and_cleanup() {
        let mut g = fixture();
        g.select("d");
        g.click("shift", "b", &HashSet::new());
        let id = g.group_selection("d", None, false);
        assert_eq!(g.order, ["home-w", "pin", "a", "b", "d", "c"]);
        g.click("clear", "", &HashSet::new());
        g.select("c");
        g.click("shift", "a", &HashSet::new());
        g.group_selection("c", Some(&id), false);
        assert_eq!(g.order, ["home-w", "pin", "b", "d", "a", "c"]);
        assert_eq!(g.members.len(), 4);
        g.detach("a");
        g.forget_member("c");
        assert!(g.selection.is_empty());
    }
}
