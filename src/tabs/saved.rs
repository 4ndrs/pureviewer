mod dialog;
use super::recovery::PreviousTabs;
pub(super) use dialog::{Dialog, consume};
use pureviewer::preferences::Store;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    name: String,
    group: PreviousTabs,
}

impl Saved {
    fn matches(&self, query: &str) -> bool {
        let matches = |s: &str| s.to_lowercase().contains(query);
        query.is_empty()
            || matches(&self.name)
            || self.group.tabs.iter().any(|tab| {
                tab.name.as_deref().is_some_and(matches)
                    || (tab.name.is_none()
                        && tab.inputs.single_path().is_none()
                        && matches("Selection"))
                    || tab
                        .inputs
                        .input_paths()
                        .any(|p| matches(&p.to_string_lossy()))
            })
    }
}

struct Library {
    original: Vec<u8>,
    items: Vec<Saved>,
}

enum Change<'a> {
    Save(&'a str, &'a PreviousTabs, bool),
    Update(usize, &'a PreviousTabs, bool),
    Rename(usize, &'a str),
    Delete(usize),
}

fn saved_group(group: &PreviousTabs, remember: bool) -> PreviousTabs {
    let mut group = group.clone();
    if !remember {
        for tab in &mut group.tabs {
            tab.selected = None;
            tab.single_image_title = None;
        }
    }
    group
}

impl Library {
    fn load(store: &Store) -> io::Result<Self> {
        let original = store.saved_galleries()?;
        let items: Vec<Saved> = serde_json::from_slice(&original)?;
        let mut names = std::collections::HashSet::new();
        if items.iter().any(|item| {
            !item.group.valid()
                || item.name.trim().is_empty()
                || !names.insert(item.name.trim().to_lowercase())
        }) {
            return Err(io::Error::other("Invalid saved galleries"));
        }
        Ok(Self { original, items })
    }

    fn taken(&self, name: &str, except: Option<usize>) -> bool {
        let key = name.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .any(|(i, item)| Some(i) != except && item.name.trim().to_lowercase() == key)
    }

    fn suggest(&self, base: &str) -> String {
        let mut name = base.trim().to_owned();
        let mut number = 2;
        let names: std::collections::HashSet<_> = self
            .items
            .iter()
            .map(|item| item.name.trim().to_lowercase())
            .collect();
        while names.contains(&name.to_lowercase()) {
            name = format!("{base} {number}");
            number += 1;
        }
        name
    }

    fn apply(&self, store: &Store, change: Change) -> io::Result<()> {
        let validate = |name: &str, index| {
            if name.trim().is_empty() {
                Err(io::Error::other("Enter a name."))
            } else if self.taken(name, index) {
                Err(io::Error::other(format!(
                    "Name already in use. Try {}.",
                    self.suggest(name.trim())
                )))
            } else {
                Ok(name.trim().to_owned())
            }
        };
        let mut items = self.items.clone();
        match change {
            Change::Save(name, group, remember) => {
                let name = validate(name, None)?;
                items.push(Saved {
                    name,
                    group: saved_group(group, remember),
                });
            }
            Change::Update(i, group, remember) => items[i].group = saved_group(group, remember),
            Change::Rename(i, name) => items[i].name = validate(name, Some(i))?,
            Change::Delete(i) => {
                items.remove(i);
            }
        }
        store.save_galleries(&self.original, &serde_json::to_vec(&items)?)
    }
}
#[cfg(test)]
mod tests {
    use super::super::recovery::Collection;
    use super::*;
    #[test]
    fn naming_and_management_never_overwrite_another_save() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let load = || Library::load(&store).unwrap();
        let group = PreviousTabs {
            id: 123,
            active: 0,
            skipped: 0,
            tabs: vec![Collection {
                single_image_title: Some("a.png".into()),
                image_view: false,
                updates_paused: false,
                inputs: crate::OpenPaths::new("/album".into(), vec![], crate::Depth::Shallow),
                selected: Some((0, "/album/a.png".into())),
                filter: None,
                name: None,
                color: None,
            }],
        };
        let save =
            |name: &str, remember| load().apply(&store, Change::Save(name, &group, remember));
        assert!(save("  ", true).is_err());
        save(" Favorites ", false).unwrap();
        assert!(save("FaVorites", true).is_err());
        assert_eq!(load().suggest("Favorites"), "Favorites 2");
        save("Favorites 2", true).unwrap();
        let library = load();
        assert_eq!(library.items[0].name, "Favorites");
        assert_eq!(library.items[0].group.tabs[0].selected, None);
        assert_eq!(library.items[0].group.tabs[0].single_image_title, None);
        assert!(
            library
                .apply(&store, Change::Rename(1, "favorites"))
                .is_err()
        );
        library.apply(&store, Change::Rename(1, "Weekend")).unwrap();
        assert!(library.apply(&store, Change::Delete(1)).is_err());
        load().apply(&store, Change::Delete(0)).unwrap();
        let library = load();
        assert_eq!(library.items.len(), 1);
        assert_eq!(library.items[0].name, "Weekend");
        assert!(library.items[0].group.tabs[0].selected.is_some());
    }
}
