// Single folders and overlapping roots normally append gaps in order. Keep
// that contiguous representation. Repeated roots interleave removals from
// distant positions. Split only their growing vectors, with one displacement
// per block when arrivals shift every later argument.
const BLOCK: usize = 256;

#[derive(Clone)]
pub(in crate::session) enum Gaps {
    Flat(Vec<usize>),
    Blocks { blocks: Vec<Block>, len: usize },
}

impl Default for Gaps {
    fn default() -> Self {
        Self::Flat(Vec::new())
    }
}

#[derive(Clone)]
pub(in crate::session) struct Block {
    // Relative positions may be negative if a new gap precedes a shifted
    // block. Absolute positions always index the collection.
    gaps: Vec<isize>,
    offset: isize,
    preceding: usize,
}

impl Block {
    fn last(&self) -> usize {
        (self.gaps.last().unwrap() + self.offset) as usize
    }

    fn before(&self, raw: usize) -> usize {
        self.gaps
            .partition_point(|&gap| gap + self.offset < raw as isize)
    }
}

impl Gaps {
    pub fn len(&self) -> usize {
        match self {
            Self::Flat(gaps) => gaps.len(),
            Self::Blocks { len, .. } => *len,
        }
    }

    pub(super) fn into_vec(self) -> Vec<usize> {
        match self {
            Self::Flat(gaps) => gaps,
            Self::Blocks { blocks, len } => {
                let mut gaps = Vec::with_capacity(len);
                for block in blocks {
                    gaps.extend(
                        block
                            .gaps
                            .into_iter()
                            .map(|gap| (gap + block.offset) as usize),
                    );
                }
                gaps
            }
        }
    }

    pub(super) fn insert(&mut self, raw: usize, repeated: bool) {
        if let Self::Flat(gaps) = self {
            // Split as the vector fills. Waiting for the next insertion
            // would double its capacity just before moving half the gaps.
            if !repeated || gaps.len() + 1 != BLOCK {
                gaps.insert(gaps.partition_point(|&gap| gap < raw), raw);
                return;
            }
            *self = Self::Blocks {
                blocks: vec![Block {
                    gaps: gaps.iter().map(|&g| g as isize).collect(),
                    offset: 0,
                    preceding: 0,
                }],
                len: BLOCK - 1,
            };
        }
        let Self::Blocks { blocks, len } = self else {
            unreachable!()
        };
        let at = blocks
            .partition_point(|b| b.last() < raw)
            .min(blocks.len() - 1);
        *len += 1;
        for later in &mut blocks[at + 1..] {
            later.preceding += 1;
        }
        let b = &mut blocks[at];
        b.gaps.insert(b.before(raw), raw as isize - b.offset);
        if b.gaps.len() == BLOCK {
            let next = Block {
                gaps: b.gaps.split_off(BLOCK / 2),
                offset: b.offset,
                preceding: b.preceding + BLOCK / 2,
            };
            blocks.insert(at + 1, next);
        }
    }

    pub(super) fn before(&self, raw: usize) -> usize {
        match self {
            Self::Flat(gaps) => gaps.partition_point(|&gap| gap < raw),
            Self::Blocks { blocks, len } => {
                let at = blocks.partition_point(|b| b.last() < raw);
                blocks.get(at).map_or(*len, |b| b.preceding + b.before(raw))
            }
        }
    }

    pub(super) fn contains(&self, raw: usize) -> bool {
        match self {
            Self::Flat(gaps) => gaps.binary_search(&raw).is_ok(),
            Self::Blocks { blocks, .. } => {
                let at = blocks.partition_point(|b| b.last() < raw);
                blocks
                    .get(at)
                    .is_some_and(|b| b.gaps.binary_search(&(raw as isize - b.offset)).is_ok())
            }
        }
    }

    pub(super) fn expand(&self, visible: usize) -> usize {
        // gap - index is the number of visible items before each hole.
        match self {
            Self::Flat(gaps) => expand(visible, gaps.len(), |i| gaps[i]),
            Self::Blocks { blocks, len } => {
                let at = blocks
                    .partition_point(|b| b.last() + 1 - b.preceding - b.gaps.len() <= visible);
                let Some(b) = blocks.get(at) else {
                    return visible + len;
                };
                expand(visible + b.preceding, b.gaps.len(), |i| {
                    (b.gaps[i] + b.offset) as usize
                })
            }
        }
    }

    pub(super) fn shift(&mut self, raw: usize, delta: isize) {
        match self {
            Self::Flat(gaps) => {
                let at = gaps.partition_point(|&gap| gap < raw);
                for gap in &mut gaps[at..] {
                    *gap = gap.wrapping_add_signed(delta);
                }
            }
            Self::Blocks { blocks, .. } => {
                let at = blocks.partition_point(|b| b.last() < raw);
                if let Some((first, rest)) = blocks[at..].split_first_mut() {
                    let i = first.before(raw);
                    if i == 0 {
                        first.offset += delta;
                    } else {
                        for gap in &mut first.gaps[i..] {
                            *gap += delta;
                        }
                    }
                    for b in rest {
                        b.offset += delta;
                    }
                }
            }
        }
    }
}

fn expand(visible: usize, mut hi: usize, gap: impl Fn(usize) -> usize) -> usize {
    let mut lo = 0;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if gap(mid) - mid <= visible {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    visible + lo
}
