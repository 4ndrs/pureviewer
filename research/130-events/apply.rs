// Standalone Newest experiment. Input is a batch of already verified path states.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Child(u32, u32); // immediate parent, basename
type Key = (Reverse<u32>, usize); // modification time, occurrence ID
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    id: usize,
    path: Child,
    version: u32,
}

struct Index {
    roots: Vec<u32>,
    generation: u64,
    touched: Option<HashSet<Child>>,
    ids: HashMap<Child, Vec<Key>>,
    ordered: BTreeMap<Key, Cell>,
    next: usize,
}

struct Snapshot {
    generation: u64,
    cells: Vec<Cell>,
    positions: Vec<usize>,
}

impl Index {
    fn new(generation: u64, roots: Vec<u32>) -> Self {
        Self {
            roots,
            generation,
            touched: Some(HashSet::new()),
            ids: HashMap::new(),
            ordered: BTreeMap::new(),
            next: 0,
        }
    }

    fn discover(&mut self, path: Child, modified: u32) {
        if self.ids.contains_key(&path)
            || self
                .touched
                .as_ref()
                .is_none_or(|live| live.contains(&path))
        {
            return;
        }
        self.add(path, modified);
    }

    fn add(&mut self, path: Child, modified: u32) {
        let mut keys = Vec::new();
        for &root in &self.roots {
            if path.0 != root {
                continue;
            }
            let id = self.next;
            self.next += 1;
            let key = (Reverse(modified), id);
            self.ordered.insert(
                key,
                Cell {
                    id,
                    path,
                    version: 0,
                },
            );
            keys.push(key);
        }
        if !keys.is_empty() {
            self.ids.insert(path, keys);
        }
    }

    fn change(&mut self, old: Child, new: Child, modified: Option<u32>) {
        // Only accept a verified same-parent pair into a vacant destination.
        assert!(old == new || old.0 == new.0 && !self.ids.contains_key(&new));
        if let Some(live) = &mut self.touched {
            live.extend([old, new]);
        }
        let Some(mut keys) = self.ids.remove(&old) else {
            if let Some(time) = modified {
                self.add(new, time);
            }
            return;
        };
        for key in &mut keys {
            let mut cell = self.ordered.remove(key).unwrap();
            if let Some(time) = modified {
                key.0 = Reverse(time);
                cell.path = new;
                cell.version += 1;
                self.ordered.insert(*key, cell);
            }
        }
        if modified.is_some() {
            self.ids.insert(new, keys);
        }
    }

    fn snapshot(&self) -> Snapshot {
        let cells: Vec<_> = self.ordered.values().copied().collect();
        let mut positions = vec![usize::MAX; self.next];
        for (i, c) in cells.iter().enumerate() {
            positions[c.id] = i;
        }
        Snapshot {
            generation: self.generation,
            cells,
            positions,
        }
    }
}

struct Reader {
    order: Snapshot,
    selected: Option<usize>,
    anchor: Option<usize>,
    follow_top: bool,
    image_open: bool,
}

impl Reader {
    fn publish(&mut self, next: Snapshot) -> Snapshot {
        if next.generation != self.order.generation {
            return next;
        }
        let first = (!next.cells.is_empty()).then_some(0);
        let same =
            |i: usize| Some(next.positions[self.order.cells[i].id]).filter(|p| *p != usize::MAX);
        if self.follow_top && !self.image_open {
            self.selected = first;
            self.anchor = first;
        } else {
            let neighbor = |i| {
                (i + 1..self.order.cells.len())
                    .chain((0..i).rev())
                    .find_map(same)
            };
            let current = self.selected.and_then(same);
            let deleted = self.selected.is_some() && current.is_none();
            self.selected = current
                .or_else(|| self.selected.and_then(neighbor))
                .or(first);
            if deleted {
                self.image_open = false;
                self.anchor = self.selected;
            } else {
                self.anchor = self
                    .anchor
                    .and_then(same)
                    .or_else(|| self.anchor.and_then(neighbor))
                    .or(first);
            }
        }
        std::mem::replace(&mut self.order, next)
    }
}

fn check_behavior() {
    let mut index = Index::new(7, vec![1, 2, 1]);
    let (a, b, c) = (Child(1, 1), Child(2, 1), Child(2, 2));
    index.discover(a, 2);
    index.discover(b, 3);
    index.discover(Child(3, 1), 4); // nested under 1
    let first = index.snapshot();
    assert_eq!(
        first.cells.iter().map(|x| x.path).collect::<Vec<_>>(),
        [b, a, a]
    );
    assert_ne!(first.cells[1].id, first.cells[2].id);

    let before = first.cells[2];
    let renamed = Child(1, 2);
    index.change(a, renamed, Some(4));
    index.change(b, b, Some(3)); // replacement with same modification time
    index.change(c, c, None); // deletion before discovery
    index.discover(a, 2);
    index.discover(c, 9);
    index.discover(b, 5);
    let next = index.snapshot();
    assert_eq!(next.cells.len(), 3);
    assert_eq!(next.cells[1].path, renamed);
    assert_eq!(next.cells[1].id, before.id);
    assert_eq!(next.cells[2].id, first.cells[0].id);
    assert_ne!(next.cells[2].version, first.cells[0].version);

    let mut reader = Reader {
        order: first,
        selected: Some(2),
        anchor: Some(1),
        follow_top: false,
        image_open: false,
    };
    reader.publish(next);
    assert_eq!((reader.selected, reader.anchor), (Some(1), Some(0)));
    reader.publish(Index::new(6, vec![5]).snapshot());
    assert_eq!(reader.order.cells.len(), 3);
    reader.follow_top = true;
    index.change(c, c, Some(7));
    reader.publish(index.snapshot());
    assert_eq!(reader.selected, Some(0));
    assert_eq!(reader.order.cells[0].path, c);

    reader.follow_top = false;
    reader.image_open = true;
    index.change(b, b, Some(9)); // open image stays current as another moves ahead
    reader.publish(index.snapshot());
    assert!(reader.image_open);
    assert_eq!(reader.selected, Some(1));
    index.change(b, b, Some(3)); // restore the pre-deletion neighbor order
    reader.publish(index.snapshot());
    index.change(c, c, None);
    index.change(renamed, renamed, None);
    index.change(a, a, Some(8)); // newest entry wasn't a neighbor
    reader.publish(index.snapshot());
    assert!(!reader.image_open);
    assert_eq!(reader.selected, Some(2));
    assert_eq!(reader.order.cells[2].path, b);
    index.change(b, b, None);
    reader.publish(index.snapshot());
    assert_eq!(reader.selected, Some(1));
    index.change(a, a, None);
    reader.publish(index.snapshot());
    assert_eq!((reader.selected, reader.anchor), (None, None));
}

fn measure(count: u32, batch: u32) {
    use std::sync::mpsc::sync_channel;
    const RUNS: usize = 51;
    let mut index = Index::new(1, vec![1]);
    for i in 0..count {
        index.discover(Child(1, i), i);
    }
    index.touched = None;
    let middle = count as usize / 2;
    let mut reader = Reader {
        order: index.snapshot(),
        selected: Some(middle),
        anchor: Some(middle - 8),
        follow_top: false,
        image_open: false,
    };
    // The main thread swaps ready snapshots only. Retire the old vectors off-thread.
    let (send, ready) = sync_channel(1);
    let (retire, old) = sync_channel(1);
    let worker = std::thread::spawn(move || {
        let mut i = count;
        for _ in 0..RUNS {
            let start = Instant::now();
            for _ in 0..batch {
                let path = Child(1, i);
                index.change(path, path, Some(i));
                i += 1;
            }
            let update = start.elapsed();
            let next = index.snapshot();
            send.send((next, update, start.elapsed())).unwrap();
            drop(old.recv().unwrap());
        }
    });
    let mut times = [Vec::new(), Vec::new(), Vec::new()];
    for n in 1..=RUNS {
        let (next, update, build) = ready.recv().unwrap();
        let start = Instant::now();
        let previous = reader.publish(next);
        let publish = start.elapsed();
        retire.try_send(previous).unwrap();
        assert_eq!(reader.selected, Some(middle + n * batch as usize));
        assert_eq!(reader.anchor, Some(middle - 8 + n * batch as usize));
        for (samples, time) in times.iter_mut().zip([update, build, publish]) {
            samples.push(time.as_nanos());
        }
    }
    worker.join().unwrap();
    print!("{count} +{batch}");
    for (name, mut samples) in ["update", "update+snapshot", "publish"]
        .into_iter()
        .zip(times)
    {
        samples.sort_unstable();
        print!(" {name}={}/{}/{}ns", samples[25], samples[48], samples[50]);
    }
    println!();
}

fn main() {
    check_behavior();
    for count in [80_000, 800_000] {
        measure(count, 1);
        measure(count, 64);
    }
}
