// SPDX-License-Identifier: GPL-3.0-only
//! Which preset comes next: a preset list played in its order or shuffled, and the way back.

use std::collections::HashSet;

use rand::seq::SliceRandom;

use crate::Collections;
use crate::builtin::{OSCILLOSCOPE, Scene, WATERFALL};

/// Which presets the visualizer plays, and how. Presets are named by their id: the path in the collection, such as
/// `Fractal/Name.milk`, or `builtin:oscilloscope` and `builtin:waterfall` for the scenes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Order {
    /// The presets to play, in their order; `None` plays all presets of the collections, sorted by id, and after
    /// them the scenes if `scenes_in_all`. Presets the collections do not hold are left out.
    pub list: Option<Vec<String>>,
    /// Each preset of the list once, in random order, before one comes again.
    pub shuffle: bool,
    /// Presets left out of every list; [`crate::Visualizer::show`] still shows them.
    pub skipped: Vec<String>,
    pub scenes_in_all: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            list: None,
            shuffle: true,
            skipped: Vec::new(),
            scenes_in_all: true,
        }
    }
}

/// Presets remembered to go back to.
const HISTORY: usize = 100;

/// The presets of an [`Order`] and where it stands.
#[derive(Debug, Default)]
pub(crate) struct Sequence {
    order: Order,
    /// The presets of the list that can be played.
    items: Vec<String>,
    /// Position in `items` of the last of them shown.
    cursor: Option<usize>,
    /// Shuffled: positions in `items` still to come in this round, the next one last.
    bag: Vec<usize>,
    /// Presets shown before the current one, the latest last, and (shuffled) those gone back over.
    back: Vec<String>,
    ahead: Vec<String>,
    current: Option<String>,
}

impl Sequence {
    /// The preset the sequence stands at: on screen, or to show again on the next attach.
    pub(crate) fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub(crate) fn set_order(&mut self, order: Order, collections: &Collections) {
        self.order = order;
        self.update(collections);
    }

    /// Take up a new order or new collections. The current preset stays unless it is skipped or gone; a list that
    /// does not hold it starts from its beginning.
    pub(crate) fn update(&mut self, collections: &Collections) {
        let skipped: HashSet<&str> = self.order.skipped.iter().map(String::as_str).collect();
        let playable = |id: &str| {
            !skipped.contains(id) && (collections.contains(id) || Scene::from_name(id).is_some())
        };
        self.items = match &self.order.list {
            Some(list) => list.iter().filter(|id| playable(id)).cloned().collect(),
            None => {
                let scenes: &[&str] = if self.order.scenes_in_all {
                    &[OSCILLOSCOPE, WATERFALL]
                } else {
                    &[]
                };
                collections
                    .ids()
                    .chain(scenes.iter().copied())
                    .filter(|id| !skipped.contains(id))
                    .map(str::to_owned)
                    .collect()
            }
        };
        self.back.retain(|id| playable(id));
        self.ahead.clear();
        if self.current.as_deref().is_some_and(|id| !playable(id)) {
            self.current = None;
        }
        self.cursor = self
            .current
            .as_ref()
            .and_then(|c| self.items.iter().position(|i| i == c));
        self.bag.clear();
    }

    /// Move on to the next preset: the one after the last shown, or (shuffled) one not shown in this round, unless
    /// presets were gone back over.
    pub(crate) fn next(&mut self) -> Option<String> {
        let id = match self.ahead.pop() {
            Some(id) => id,
            None => self.pick()?,
        };
        Some(self.go(id))
    }

    /// Move back: to the preset before in the list, or (shuffled) the one shown before.
    pub(crate) fn previous(&mut self) -> Option<String> {
        if self.order.shuffle {
            let id = self.back.pop()?;
            if let Some(c) = self.current.replace(id.clone()) {
                self.ahead.push(c);
            }
            return Some(id);
        }
        let n = self.items.len();
        let i = self.cursor.map_or(n, |c| c + n).checked_sub(1)? % n;
        self.cursor = Some(i);
        Some(self.go(self.items[i].clone()))
    }

    /// Move to preset `id`, of the list or not, if the collections hold it; the list goes on after it.
    pub(crate) fn show(&mut self, id: &str, collections: &Collections) -> Option<String> {
        if !collections.contains(id) && Scene::from_name(id).is_none() {
            return None;
        }
        if let Some(i) = self.items.iter().position(|x| x == id) {
            self.cursor = Some(i);
            self.bag.retain(|&j| j != i);
        }
        self.ahead.clear();
        if self.current.as_deref() == Some(id) {
            return Some(id.to_owned());
        }
        Some(self.go(id.to_owned()))
    }

    /// Preset `id`, just moved to, could not be shown: it is not gone back to, and the next move goes past it.
    pub(crate) fn failed(&mut self, id: &str) {
        if self.current.as_deref() == Some(id) {
            self.current = None;
        }
    }

    fn pick(&mut self) -> Option<String> {
        let n = self.items.len();
        if n == 0 {
            return None;
        }
        let i = if self.order.shuffle {
            if self.bag.is_empty() {
                self.bag = (0..n).collect();
                self.bag.shuffle(&mut rand::rng());
                // a new round does not start with the preset just shown
                if self.bag.last() == self.cursor.as_ref() {
                    self.bag.swap(0, n - 1);
                }
            }
            self.bag.pop()?
        } else {
            self.cursor.map_or(0, |c| (c + 1) % n)
        };
        self.cursor = Some(i);
        Some(self.items[i].clone())
    }

    fn go(&mut self, id: String) -> String {
        if let Some(c) = self.current.replace(id.clone()) {
            if self.back.len() == HISTORY {
                self.back.remove(0);
            }
            self.back.push(c);
        }
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collections() -> Collections {
        Collections::of(&["A/1.milk", "A/2.milk", "B/3.milk", "B/4.milk"])
    }

    fn sequence(order: Order) -> Sequence {
        let mut s = Sequence::default();
        s.set_order(order, &collections());
        s
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn steps(s: &mut Sequence, n: usize, step: fn(&mut Sequence) -> Option<String>) -> Vec<String> {
        (0..n).filter_map(|_| step(s)).collect()
    }

    #[test]
    fn a_list_plays_in_its_order_without_skipped_and_unknown_presets() {
        let mut s = sequence(Order {
            list: Some(ids(&[
                "B/4.milk",
                "gone.milk",
                "A/1.milk",
                "builtin:waterfall",
                "A/2.milk",
            ])),
            shuffle: false,
            skipped: ids(&["A/2.milk"]),
            scenes_in_all: true,
        });
        let forward = steps(&mut s, 4, Sequence::next);
        assert_eq!(
            forward,
            ["B/4.milk", "A/1.milk", "builtin:waterfall", "B/4.milk"]
        );
        let back = steps(&mut s, 2, Sequence::previous);
        assert_eq!(back, ["builtin:waterfall", "A/1.milk"]);
    }

    #[test]
    fn all_presets_come_sorted_with_the_scenes_after_them_if_wanted() {
        let mut s = sequence(Order {
            shuffle: false,
            ..Order::default()
        });
        let all = steps(&mut s, 6, Sequence::next);
        assert_eq!(
            all,
            [
                "A/1.milk",
                "A/2.milk",
                "B/3.milk",
                "B/4.milk",
                "builtin:oscilloscope",
                "builtin:waterfall"
            ]
        );
        s.set_order(
            Order {
                shuffle: false,
                scenes_in_all: false,
                ..Order::default()
            },
            &collections(),
        );
        // the scene on screen stays, and the list starts from its beginning
        assert_eq!(s.current(), Some("builtin:waterfall"));
        assert_eq!(s.next().as_deref(), Some("A/1.milk"));
    }

    #[test]
    fn shuffled_each_preset_comes_once_before_one_repeats() {
        let mut s = sequence(Order::default());
        for _ in 0..20 {
            let mut round = steps(&mut s, 6, Sequence::next);
            round.sort();
            assert_eq!(
                round,
                [
                    "A/1.milk",
                    "A/2.milk",
                    "B/3.milk",
                    "B/4.milk",
                    "builtin:oscilloscope",
                    "builtin:waterfall"
                ]
            );
        }
        // no preset twice in a row across rounds
        let run = steps(&mut s, 60, Sequence::next);
        assert!(run.windows(2).all(|w| w[0] != w[1]), "{run:?}");
    }

    #[test]
    fn shuffled_previous_and_next_walk_the_history() {
        let mut s = sequence(Order::default());
        let shown = steps(&mut s, 3, Sequence::next);
        assert_eq!(s.previous().as_ref(), Some(&shown[1]));
        assert_eq!(s.previous().as_ref(), Some(&shown[0]));
        assert_eq!(s.previous(), None, "nothing before the first");
        assert_eq!(steps(&mut s, 2, Sequence::next), shown[1..]);
    }

    #[test]
    fn a_preset_shown_directly_continues_the_list_after_it() {
        let c = collections();
        let mut s = sequence(Order {
            shuffle: false,
            ..Order::default()
        });
        assert_eq!(s.show("B/3.milk", &c).as_deref(), Some("B/3.milk"));
        assert_eq!(s.next().as_deref(), Some("B/4.milk"));
        assert_eq!(s.show("C/unknown.milk", &c), None);
        // skipped ones too, on request
        s.set_order(
            Order {
                shuffle: false,
                skipped: ids(&["A/1.milk"]),
                ..Order::default()
            },
            &c,
        );
        assert_eq!(s.show("A/1.milk", &c).as_deref(), Some("A/1.milk"));
        // shuffled, the one shown does not come again in this round
        let mut s = sequence(Order::default());
        s.next();
        s.show("A/2.milk", &c);
        let rest = steps(&mut s, 4, Sequence::next);
        assert!(!rest.iter().any(|id| id == "A/2.milk"), "{rest:?}");
    }

    #[test]
    fn a_skipped_preset_leaves_the_screen_and_the_history() {
        let c = collections();
        let mut s = sequence(Order {
            shuffle: false,
            ..Order::default()
        });
        steps(&mut s, 3, Sequence::next);
        assert_eq!(s.current(), Some("B/3.milk"));
        s.set_order(
            Order {
                skipped: ids(&["B/3.milk", "A/2.milk"]),
                ..Order::default()
            },
            &c,
        );
        assert_eq!(s.current(), None);
        // shuffled now: back through what is left of the history
        assert_eq!(s.previous().as_deref(), Some("A/1.milk"));
        assert_eq!(s.previous(), None);
    }

    #[test]
    fn a_preset_that_fails_is_passed_over() {
        let mut s = sequence(Order {
            shuffle: false,
            ..Order::default()
        });
        s.next();
        s.next();
        assert_eq!(s.next().as_deref(), Some("B/3.milk"));
        s.failed("B/3.milk");
        assert_eq!(s.next().as_deref(), Some("B/4.milk"));
        // going back skips it too, as the retry goes on
        assert_eq!(s.previous().as_deref(), Some("B/3.milk"));
        s.failed("B/3.milk");
        assert_eq!(s.previous().as_deref(), Some("A/2.milk"));
        // shuffled, it is not in the history
        let mut s = sequence(Order::default());
        let first = s.next().expect("first");
        let broken = s.next().expect("second");
        s.failed(&broken);
        s.next();
        assert_eq!(s.previous(), Some(first));
    }
}
