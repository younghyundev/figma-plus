// Frozen strip geometry keeps the preview from changing its own hit targets.
use super::*;
use std::collections::HashSet;

struct Item {
    index: usize,
    header: bool,
    left: f64,
    width: f64,
}

impl Group {
    pub(super) fn drag(&mut self, key: &str, args: &str, pins: &HashSet<String>) {
        let mut numbers = args
            .split(',')
            .map(|s| s.parse::<f64>().ok().filter(|v| v.is_finite()));
        let Some(left) = numbers.next().flatten() else {
            return;
        };
        let Some(width) = numbers.next().flatten().filter(|v| *v > 0.) else {
            return;
        };
        let mut x = 0.;
        let mut items = Vec::new();
        let mut start = None;
        for (index, k) in self.order.iter().enumerate() {
            if is_home(k) {
                continue;
            }
            let set = self.of(k);
            let valid = pins.contains(k) == pins.contains(key);
            if let Some(s) = set {
                if index == 0 || self.of(&self.order[index - 1]) != set {
                    let Some(w) = numbers.next().flatten().filter(|w| *w > 0.) else {
                        return;
                    };
                    if valid {
                        items.push(Item {
                            index,
                            header: true,
                            left: x,
                            width: w,
                        });
                    }
                    x += w;
                }
                if !s.expanded {
                    continue;
                }
            }
            if k == key {
                start = Some(items.len());
            }
            if valid {
                items.push(Item {
                    index,
                    header: false,
                    left: x,
                    width,
                });
            }
            x += width;
            if set.is_some() && self.order.get(index + 1).and_then(|n| self.of(n)) != set {
                x += 12.;
            }
        }
        let Some(start) = start else { return };
        let origin = items[start].left;
        if (left - origin).abs() < 12.5 {
            return;
        }
        // Crossing the pinned boundary goes before the first regular item,
        // even if its header is narrower than the probe inset.
        if left < items[0].left {
            self.place(key, items[0].index, None);
            return;
        }
        let probe = if left > origin {
            left + width - 25.
        } else {
            left + 25.
        };
        let mut best = start;
        let mut distance = f64::INFINITY;
        for (i, t) in items.iter().enumerate() {
            if left >= t.left && left + width <= t.left + t.width {
                best = i;
                break;
            }
            let d = (probe - t.left - t.width / 2.).abs();
            if d < distance {
                best = i;
                distance = d;
            }
        }
        let t = &items[best];
        let f = ((probe - t.left) / t.width).clamp(0., 1.);
        let s = self.of(&self.order[t.index]);
        let previous = t
            .index
            .checked_sub(1)
            .and_then(|i| self.of(&self.order[i]))
            .filter(|p| p.expanded && (t.header || s.is_none()));
        let leftward = best < start;
        let rightward = best > start;
        let mut slot = t.index + usize::from(rightward && !t.header);
        let mut target = s;
        if t.header {
            let Some(header) = s else { return };
            if !header.expanded {
                if f >= 0.5 {
                    slot = self.bounds(&header.id).unwrap().1 + 1;
                }
                target = None;
            } else if leftward {
                target = None;
            }
        }
        // A boundary can change membership even at the original sort index.
        if !leftward
            && !t.header
            && s.is_some_and(|v| self.bounds(&v.id).unwrap().1 == t.index)
            && f > 0.825
        {
            target = None;
        } else if !rightward && (leftward || s.is_none()) && f < 0.175 && previous.is_some() {
            target = previous;
        } else if best == start {
            return;
        }
        self.place(key, slot, target.map(|v| v.id.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(expanded: bool) -> Group {
        let mut g = Group::default();
        for k in ["pin", "a", "b", "c", "d"] {
            g.register(k);
        }
        let id = g.new_set("a", false);
        g.append("b", &id);
        g.sets[0].expanded = expanded;
        g
    }
    fn moved(key: &str, x: f64, expanded: bool) -> Group {
        let mut g = fixture(expanded);
        g.drag(key, &format!("{x},200,80"), &["pin".to_string()].into());
        g
    }
    #[test]
    fn singleton_preview_and_drop_use_the_same_pointer_position() {
        let mut g = Group::default();
        g.register("a");
        g.register("b");
        g.new_set("b", false);
        let mut preview = g.clone();
        // Two 152pt tabs, a 200pt header and a 13pt movement to the right.
        preview.drag("b", "365,152,200", &HashSet::new());
        assert!(preview.sets.is_empty());
        assert_eq!(preview.order, ["a", "b"]);
        g.drag("b", "365,152,200", &HashSet::new());
        assert_eq!(g.order, preview.order);
        assert!(g.sets.is_empty());
    }
    #[test]
    fn pin_order_across_first_and_last_group() {
        let mut g = Group::default();
        for key in ["pin", "a", "b"] {
            g.register(key);
        }
        g.reorder("pin", 2);
        assert_eq!(g.order, ["a", "b", "pin"]);
        let id = g.new_set("b", false);
        g.arrange_pins(&["pin".to_string()].into());
        assert_eq!(g.order, ["pin", "a", "b"]);
        g.dissolve(&id);
        assert_eq!(g.order, ["pin", "a", "b"]);
        g.reorder("b", 0);
        assert_eq!(g.order, ["b", "pin", "a"]);
    }
    #[test]
    fn edge_thresholds_and_jitter() {
        // Last member starts at 480, next tab at 692.
        for dx in [4., 12.49] {
            assert!(moved("b", 480. + dx, true).of("b").is_some());
            assert!(moved("c", 692. - dx, true).of("c").is_none());
        }
        assert!(moved("b", 492.5, true).of("b").is_none());
        assert!(moved("c", 679.5, true).of("c").is_some());
        for (x, inside) in [(470., true), (470.1, false)] {
            assert_eq!(moved("a", x, true).of("a").is_some(), inside);
        }
        for (x, inside) in [(702., false), (701.9, true)] {
            assert_eq!(moved("d", x, true).of("d").is_some(), inside);
        }
    }
    #[test]
    fn floating_edge_reorders_and_respects_direction() {
        assert_eq!(moved("c", 793., true).order, ["pin", "a", "b", "d", "c"]);
        let g = moved("a", 490., true);
        assert_eq!(g.order, ["pin", "b", "a", "c", "d"]);
        assert!(g.of("a").is_none());
        let g = moved("c", 215., true);
        assert_eq!(g.order, ["pin", "c", "a", "b", "d"]);
        assert!(g.of("c").is_none());
        let mut g = fixture(true);
        g.register("lead");
        g.place("lead", 1, None);
        g.drag("lead", "265,200,80", &["pin".to_string()].into());
        assert_eq!(g.of("lead"), g.of("a"));
    }
    #[test]
    fn collapsed_halves_and_pin_clamp() {
        for (x, index) in [(214., 1), (215., 3), (240., 3)] {
            let g = moved("c", x, false);
            assert_eq!(g.order[index], "c");
            assert!(g.of("c").is_none() && !g.sets[0].expanded);
        }
        let g = moved("b", 0., true);
        assert_eq!(g.order, ["pin", "b", "a", "c", "d"]);
        assert!(g.of("b").is_none());
        let mut narrow = fixture(false);
        narrow.drag("c", "199,200,32", &["pin".to_string()].into());
        assert_eq!(narrow.order, ["pin", "c", "a", "b", "d"]);
        assert_eq!(moved("pin", 600., true).order, fixture(true).order);
    }
}
