use super::*;
use std::collections::HashSet;

impl Group {
    // The anchor is the first document after the drop, or empty at the end.
    pub(super) fn move_group(&mut self, id: &str, before: &str, pins: &HashSet<String>) {
        let Some((a, b)) = self.bounds(id) else {
            return;
        };
        let slot = if before.is_empty() {
            self.order.len()
        } else {
            let Some(i) = self.order.iter().position(|k| k == before) else {
                return;
            };
            i
        };
        if (a..=b + 1).contains(&slot)
            || self.order[slot..]
                .iter()
                .any(|k| is_home(k) || pins.contains(k))
            || (slot > 0
                && slot < self.order.len()
                && self.members.contains_key(before)
                && self.members.get(before) == self.members.get(&self.order[slot - 1]))
        {
            return;
        }
        let block: Vec<_> = self.order.drain(a..=b).collect();
        let at = if slot > a { slot - block.len() } else { slot };
        self.order.splice(at..at, block);
    }

    fn transferable(
        &self,
        id: &str,
        destination: Option<&str>,
        eligible: impl Fn(&str) -> bool,
    ) -> Option<&[String]> {
        let (a, b) = self.bounds(id)?;
        let keys = &self.order[a..=b];
        if destination.is_none() && keys.len() == self.order.len() {
            return None;
        }
        keys.iter()
            .all(|k| {
                self.members.get(k).is_some_and(|v| v == id)
                    && self.can_transfer(k, destination)
                    && eligible(k)
            })
            .then_some(keys)
    }

    fn insert_group(&mut self, mut set: TabGroup, keys: &[String]) {
        if self.info(&set.id).is_some() {
            set.id = fresh_id();
        }
        for k in keys {
            self.members.insert(k.clone(), set.id.clone());
            self.order.push(k.clone());
        }
        self.sets.push(set);
    }
}

pub(super) fn transfer_group(w: &Tab, id: &str, destination: Option<&str>) -> tauri::Result<()> {
    let app = w.app_handle();
    let source = w.window();
    let old = group(app, source.label());
    let Some(set) = old.info(id) else {
        return Ok(());
    };
    let Some(keys) = old.transferable(id, destination, |k| !policy::pinned(app, k)) else {
        return Ok(());
    };
    let Some(moving) = keys
        .iter()
        .map(|k| Tab::get(app, k).filter(|t| in_menu_window(source.label(), t)))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(());
    };
    let dest = if let Some(label) = destination {
        let Some(target) = Tab::get(app, label).filter(|t| in_menu_window(t.window().label(), t))
        else {
            return Ok(());
        };
        if target.window().label() == source.label() {
            return Ok(());
        }
        target.window()
    } else {
        offset_host(app, Some(&source))?
    };
    // Publish the model only after every live view has changed parent.
    for (i, tab) in moving.iter().enumerate() {
        if let Err(err) = tab.reparent(&dest) {
            for t in moving[..=i].iter().rev() {
                let _ = t.reparent(&source);
            }
            if destination.is_none() {
                let _ = dest.destroy();
            }
            return Err(err);
        }
    }
    let active = moving.iter().find(|t| t.label() == old.active);
    let successor = {
        let state = app.state::<State>();
        let mut model = state.lock().unwrap();
        let from = model.groups.get_mut(source.label()).unwrap();
        // Remove the active member last so its successor stays in the source.
        for key in keys.iter().filter(|k| **k != old.active) {
            from.detach(key);
        }
        let next = active.and_then(|t| from.detach(t.label()));
        model
            .groups
            .get_mut(dest.label())
            .unwrap()
            .insert_group(set.clone(), keys);
        next
    };
    for t in &moving {
        desktop::remove(&source, t.label());
        desktop::update(t, None);
    }
    sync(&source, "");
    pins(&dest);
    let empty = keys.len() == old.order.len();
    if let Some(next) = successor.and_then(|k| Tab::get(app, &k)) {
        select(&next)?;
    } else if !empty && active.is_some() {
        crate::show_home(&source, w.private())?;
    }
    dest.show()?;
    if let Some(tab) = active {
        select(tab)?;
    } else if destination.is_none() {
        if set.expanded {
            select(&moving[0])?;
        } else {
            crate::show_home(&dest, moving[0].private())?;
        }
    } else {
        if dest.is_minimized()? {
            dest.unminimize()?;
        }
        dest.set_focus()?;
    }
    if empty {
        source.destroy()?;
    }
    tabs::snapshot(app);
    Ok(())
}

pub(super) fn smoke(a: &Tab, b: &Tab) -> tauri::Result<()> {
    let app = a.app_handle();
    let host = a.window();
    let run = |cmd: String| desktop::smoke_command(&host, &format!("group/{cmd}"));
    let add = || {
        crate::build_tab(
            &host,
            crate::Url::parse(crate::HOME).unwrap(),
            false,
            true,
            false,
        )
    };
    let c = add()?;
    let d = add()?;
    let keep = add()?;
    let views = [a.view()?.label().to_owned(), b.view()?.label().to_owned()];
    let pair = |first: &Tab, second: &Tab| -> tauri::Result<()> {
        run("clear/".into());
        select(second)?;
        run(format!("shift/{}", first.label()));
        select(first)?;
        run(format!("context/{}", second.label()));
        Ok(())
    };
    pair(a, b)?;
    run(format!("new/{}", b.label()));
    let id = membership(a).unwrap().id;
    assert_eq!(membership(a), membership(b));
    run(format!("move/{id}/"));
    assert_eq!(
        order(app, host.label()),
        [c.label(), d.label(), keep.label(), a.label(), b.label()]
    );
    pair(&c, &d)?;
    run(format!("add/{}/{id}", d.label()));
    run(format!("name/{id}/Move"));
    run(format!("color/{id}/5"));
    let keys = [a.label(), b.label(), c.label(), d.label()];
    let verify = |window: &tauri::Window, expanded: bool| {
        let expected = TabGroup {
            id: id.clone(),
            name: "Move".into(),
            color: 5,
            expanded,
        };
        assert!(order(app, window.label()).ends_with(&keys.map(str::to_owned)));
        for t in [a, b, &c, &d] {
            assert_eq!(t.window().label(), window.label());
            assert_eq!(membership(t).as_ref(), Some(&expected));
        }
        assert_eq!(a.view().unwrap().label(), views[0]);
        assert_eq!(b.view().unwrap().label(), views[1]);
    };
    verify(&host, true);
    run(format!("transfer/{id}"));
    let detached = a.window();
    assert_ne!(detached.label(), host.label());
    verify(&detached, true);
    assert!(keep.selected() && c.selected());
    assert_eq!(order(app, host.label()), [keep.label()]);
    assert!(group(app, host.label()).selection.is_empty());
    desktop::smoke_command(&detached, &format!("group/transfer/{id}/{}", keep.label()));
    verify(&host, true);
    assert!(c.selected() && order(app, detached.label()).is_empty());
    run(format!("toggle/{id}"));
    assert!(keep.selected());
    run(format!("transfer/{id}"));
    let collapsed = a.window();
    assert_ne!(collapsed.label(), host.label());
    verify(&collapsed, false);
    let home = menu_source(app, collapsed.label()).unwrap();
    assert!(is_home(home.label()));
    desktop::smoke_command(&collapsed, &format!("group/transfer/{id}/{}", keep.label()));
    verify(&host, false);
    assert_eq!(
        order(app, host.label()),
        [keep.label(), a.label(), b.label(), c.label(), d.label()]
    );
    assert!(order(app, collapsed.label()).is_empty() && home.selected());
    home.view()?.close()?;
    policy::forget(app, home.label(), None);
    collapsed.destroy()?;
    forget_host(app, collapsed.label());
    run(format!("ungroup/{id}"));
    select(b)?;
    for tab in [&keep, &c, &d] {
        close_inner(tab, false)?;
    }
    assert_eq!(order(app, host.label()), [a.label(), b.label()]);
    eprintln!("Multi-selection, group reorder, detach and rejoin OK");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_groups_only_cross_complete_blocks() {
        let mut g = Group::default();
        for k in ["pin", "a", "b", "c", "d", "e"] {
            g.register(k);
        }
        let x = g.new_set("a", false);
        g.append("b", &x);
        let y = g.new_set("c", false);
        g.append("d", &y);
        let pins = HashSet::from(["pin".into()]);
        for anchor in ["pin", "d"] {
            g.move_group(&x, anchor, &pins);
            assert_eq!(g.order, ["pin", "a", "b", "c", "d", "e"]);
        }
        g.sets[1].expanded = false;
        g.move_group(&x, "e", &pins);
        assert_eq!(g.order, ["pin", "c", "d", "a", "b", "e"]);
        g.move_group(&x, "c", &pins);
        assert_eq!(g.order, ["pin", "a", "b", "c", "d", "e"]);
    }

    #[test]
    fn only_group_can_join_but_cannot_tear_off() {
        let mut g = Group::default();
        g.register("a");
        g.register("b");
        let id = g.new_set("a", false);
        g.append("b", &id);
        assert!(g.transferable(&id, None, |_| true).is_none());
        assert_eq!(
            g.transferable(&id, Some("other"), |_| true).unwrap(),
            ["a", "b"]
        );
        g.register("c");
        assert!(g.transferable(&id, None, |_| true).is_some());
    }

    #[test]
    fn preflight_and_destination_identity() {
        let mut g = Group::default();
        g.register("a");
        g.register("b");
        let id = g.new_set("a", false);
        g.append("b", &id);
        g.register("home-w");
        g.sets[0].expanded = false;
        let set = g.sets[0].clone();
        assert!(g.transferable(&id, None, |k| k != "b").is_none());
        let keys = g.transferable(&id, None, |_| true).unwrap();
        let mut dest = Group::default();
        dest.insert_group(set.clone(), keys);
        assert_eq!(dest.of("b"), Some(&set));
        dest.insert_group(set.clone(), &["c".into(), "d".into()]);
        assert_eq!(dest.order, ["a", "b", "c", "d"]);
        let other = dest.of("c").unwrap();
        assert_ne!(other.id, id);
        assert_eq!(other, dest.of("d").unwrap());
        assert_eq!(other.name, set.name);
        assert_eq!(other.color, set.color);
        assert!(!other.expanded);
    }
}
