//! The list as a tree: files added on their own stay flat, files that came from an
//! added folder sit under that folder and its subfolders, like a repository file view.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::state::Row;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Folder { path: PathBuf, name: String, depth: usize, files: usize, open: bool },
    File { row: usize, depth: usize },
}

impl Item {
    pub fn depth(&self) -> usize {
        match self {
            Item::Folder { depth, .. } | Item::File { depth, .. } => *depth,
        }
    }
}

#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, usize)>,
}

impl Dir {
    fn count(&self) -> usize {
        self.files.len() + self.dirs.values().map(Dir::count).sum::<usize>()
    }

    fn flatten(&self, path: &Path, depth: usize, collapsed: &HashSet<PathBuf>, out: &mut Vec<Item>) {
        for (name, dir) in &self.dirs {
            let path = path.join(name);
            let open = !collapsed.contains(&path);
            out.push(Item::Folder { path: path.clone(), name: name.clone(), depth, files: dir.count(), open });
            if open {
                dir.flatten(&path, depth + 1, collapsed, out);
            }
        }
        let mut files = self.files.clone();
        files.sort_by_key(|(name, _)| name.to_lowercase());
        out.extend(files.into_iter().map(|(_, row)| Item::File { row, depth }));
    }
}

/// Lays the rows out as a tree. Each added folder appears where its first file was added,
/// with subfolders before files, both by name; loose files keep the order they came in.
pub fn flatten(rows: &[Row], roots: &[PathBuf], collapsed: &HashSet<PathBuf>, include: impl Fn(&Row) -> bool) -> Vec<Item> {
    let mut trees: Vec<(PathBuf, Dir)> = Vec::new();
    let mut order: Vec<Result<usize, usize>> = Vec::new();
    for (ix, row) in rows.iter().enumerate().filter(|(_, row)| include(row)) {
        // The deepest added folder holding this file owns it.
        let root = roots.iter().filter(|root| row.path.starts_with(root) && row.path != **root).max_by_key(|root| root.as_os_str().len());
        let Some(root) = root else {
            order.push(Ok(ix));
            continue;
        };
        let tree = match trees.iter().position(|(path, _)| path == root) {
            Some(position) => position,
            None => {
                trees.push((root.clone(), Dir::default()));
                order.push(Err(trees.len() - 1));
                trees.len() - 1
            }
        };
        let relative = row.path.strip_prefix(root).unwrap_or(&row.path);
        let parts: Vec<String> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let Some((file, folders)) = parts.split_last() else { continue };
        let mut dir = &mut trees[tree].1;
        for folder in folders {
            dir = dir.dirs.entry(folder.clone()).or_default();
        }
        dir.files.push((file.clone(), ix));
    }

    let mut out = Vec::new();
    for entry in order {
        match entry {
            Ok(ix) => out.push(Item::File { row: ix, depth: 0 }),
            Err(tree) => {
                let (root, dir) = &trees[tree];
                let open = !collapsed.contains(root);
                let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string());
                out.push(Item::Folder { path: root.clone(), name, depth: 0, files: dir.count(), open });
                if open {
                    dir.flatten(root, 1, collapsed, &mut out);
                }
            }
        }
    }
    out
}

/// Every folder in the tree, open or not: what "collapse all" closes.
pub fn folders(rows: &[Row], roots: &[PathBuf]) -> Vec<PathBuf> {
    flatten(rows, roots, &HashSet::new(), |_| true)
        .into_iter()
        .filter_map(|item| match item {
            Item::Folder { path, .. } => Some(path),
            Item::File { .. } => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FileList;

    fn rows(paths: &[&str]) -> FileList {
        let mut list = FileList::default();
        list.add(paths.iter().map(PathBuf::from).collect());
        list
    }

    #[test]
    fn loose_files_stay_flat_and_folder_files_nest_under_their_folder() {
        let list = rows(&["/a/loose.jpg", "/photos/trip/b.jpg", "/photos/a.jpg", "/photos/trip/a.jpg"]);
        let items = flatten(list.rows(), &[PathBuf::from("/photos")], &HashSet::new(), |_| true);
        let names: Vec<String> = items
            .iter()
            .map(|item| match item {
                Item::Folder { name, depth, files, .. } => format!("{depth}:{name}/({files})"),
                Item::File { row, depth } => format!("{depth}:{}", list.rows()[*row].name),
            })
            .collect();
        assert_eq!(names, ["0:loose.jpg", "0:photos/(3)", "1:trip/(2)", "2:a.jpg", "2:b.jpg", "1:a.jpg"]);
    }

    #[test]
    fn a_collapsed_folder_hides_what_is_inside_it() {
        let list = rows(&["/photos/trip/a.jpg", "/photos/b.jpg"]);
        let collapsed = HashSet::from([PathBuf::from("/photos/trip")]);
        let items = flatten(list.rows(), &[PathBuf::from("/photos")], &collapsed, |_| true);
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[1], Item::Folder { open: false, files: 1, .. }));
    }
}
