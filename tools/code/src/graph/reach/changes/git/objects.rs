//! The file contents of one change, which Git gives in batches: one run for many files, and never
//! more in memory than a batch and what was read shortly before it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most file bytes that one run of Git gives, unless one file alone is larger.
const BATCH: usize = 16 * 1024 * 1024;

/// The most file bytes that are held for a second read.
const HELD: usize = 64 * 1024 * 1024;

/// The longest header of a blob: a name of 64 digits, its type, its size and the line ends.
const HEADER: usize = 128;

#[derive(Default)]
pub(super) struct Objects {
    /// The size of each blob that the change will ask for.
    pub(super) sizes: BTreeMap<String, usize>,
    pub(super) held: HashMap<String, Vec<u8>>,
}

impl Objects {
    /// The blobs to read in one run, `wanted` among them, and the most that Git prints for them.
    /// `None`: Git holds no such blob.
    pub(super) fn next(&self, wanted: &str) -> Option<(BTreeSet<&str>, usize)> {
        let mut bytes = *self.sizes.get(wanted)? + HEADER;
        let mut batch = BTreeSet::new();
        let others = self
            .sizes
            .iter()
            .filter(|(object, _)| *object != wanted && !self.held.contains_key(*object));
        for (object, size) in others {
            if bytes + size + HEADER > BATCH {
                continue;
            }
            bytes += size + HEADER;
            batch.insert(object.as_str());
        }
        let (wanted, _) = self.sizes.get_key_value(wanted)?;
        batch.insert(wanted);
        Some((batch, bytes))
    }

    pub(super) fn keep(&mut self, read: Vec<(String, Vec<u8>)>) {
        let size = |held: &Vec<u8>| held.len();
        let held: usize = self.held.values().map(size).sum();
        let new: usize = read.iter().map(|(_, bytes)| bytes.len()).sum();
        if held + new > HELD {
            self.held.clear();
        }
        self.held.extend(read);
    }
}

/// The size of each blob in the answer of `cat-file --batch-check`. A missing object has none.
pub(super) fn sizes(printed: &str) -> BTreeMap<String, usize> {
    printed.lines().filter_map(header).collect()
}

fn header(line: &str) -> Option<(String, usize)> {
    let mut words = line.split(' ');
    let object = words.next()?;
    (words.next()? == "blob").then_some(())?;
    Some((object.to_owned(), words.next()?.parse().ok()?))
}

/// The blobs in the answer of `cat-file --batch`. `None`: it is not of that form.
pub(super) fn contents(mut printed: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut blobs = Vec::new();
    while !printed.is_empty() {
        let end = printed.iter().position(|byte| *byte == b'\n')?;
        let (line, rest) = printed.split_at_checked(end)?;
        let (object, size) = header(str::from_utf8(line).ok()?)?;
        let (bytes, rest) = rest.get(1..)?.split_at_checked(size)?;
        blobs.push((object, bytes.to_vec()));
        printed = rest.strip_prefix(b"\n")?;
    }
    Some(blobs)
}

#[cfg(test)]
mod tests {
    use super::{BATCH, HEADER, HELD, Objects, contents, sizes};

    #[test]
    fn a_batch_is_read_blob_by_blob_whatever_its_bytes_are() {
        let printed = b"aa blob 3\na\nb\nbb blob 0\n\ncc blob 2\n\xff\n\n";
        let read = contents(printed).expect("three blobs");
        assert_eq!(
            read,
            [
                ("aa".to_owned(), b"a\nb".to_vec()),
                ("bb".to_owned(), Vec::new()),
                ("cc".to_owned(), b"\xff\n".to_vec()),
            ]
        );
        assert!(contents(b"aa blob 9\nshort\n").is_none());
        assert!(contents(b"aa missing\n").is_none());
    }

    #[test]
    fn a_missing_object_has_no_size_and_no_batch() {
        let objects = Objects { sizes: sizes("aa blob 3\nbb missing\ncc commit 9\n"), ..Objects::default() };
        assert_eq!(objects.sizes.len(), 1);
        assert!(objects.next("bb").is_none());
        let (batch, bytes) = objects.next("aa").expect("a blob");
        assert_eq!((batch.len(), bytes), (1, 3 + HEADER));
    }

    #[test]
    fn a_batch_holds_what_fits_and_always_the_wanted_blob() {
        let sizes = [("aa", BATCH), ("bb", 10), ("cc", 20)].map(|(object, size)| (object.to_owned(), size));
        let mut objects = Objects { sizes: sizes.into(), ..Objects::default() };
        let (large, _) = objects.next("aa").expect("the large blob");
        assert_eq!(large.into_iter().collect::<Vec<_>>(), ["aa"]);
        let (small, _) = objects.next("cc").expect("a small blob");
        assert_eq!(small.into_iter().collect::<Vec<_>>(), ["bb", "cc"]);

        objects.keep(vec![("bb".to_owned(), vec![0; 10])]);
        objects.keep(vec![("aa".to_owned(), vec![0; HELD])]);
        assert_eq!(
            objects.held.len(),
            1,
            "what was read before gives way at the bound"
        );
    }
}
