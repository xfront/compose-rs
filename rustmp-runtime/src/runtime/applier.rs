//! 对齐 `androidx.compose.runtime.Applier` / `AbstractApplier` 的节点树变更抽象。
//!
//! Kotlin 的 Applier 通过 up/down 在节点树上移动，并提供 insert/remove/move/clear。
//! 本层用索引 arena 表示树，避免引用生命周期问题；`r#move` 对应 Kotlin 的 `move`。

/// 对齐 `Applier<N>`。
pub trait Applier<N> {
    fn clear(&mut self);
    fn insertTopDown(&mut self, index: usize, instance: N);
    fn insertBottomUp(&mut self, index: usize, instance: N);
    fn remove(&mut self, index: usize) -> N;
    fn r#move(&mut self, from: usize, to: usize, count: usize);
    fn current(&self) -> &N;
    fn up(&mut self);
    fn down(&mut self, index: usize);
}

#[derive(Clone, Debug)]
struct TreeNode<N> {
    value: Option<N>,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// 以索引 arena 表示的节点树，支持按位置插入/删除/移动。
#[derive(Clone, Debug)]
pub struct NodeTree<N> {
    nodes: Vec<TreeNode<N>>,
    roots: Vec<usize>,
}

impl<N> Default for NodeTree<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<N> NodeTree<N> {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            roots: Vec::new(),
        }
    }

    /// 插入根节点，返回其索引。
    pub fn insertRoot(&mut self, value: N) -> usize {
        let index = self.nodes.len();
        self.nodes.push(TreeNode {
            value: Some(value),
            parent: None,
            children: Vec::new(),
        });
        self.roots.push(index);
        index
    }

    /// 在 `parent` 的第 `index` 个孩子位置插入节点，返回新节点索引。
    pub fn insert(&mut self, parent: usize, index: usize, value: N) -> usize {
        let new_index = self.nodes.len();
        self.nodes.push(TreeNode {
            value: Some(value),
            parent: Some(parent),
            children: Vec::new(),
        });
        let children = &mut self.nodes[parent].children;
        let position = index.min(children.len());
        children.insert(position, new_index);
        new_index
    }

    /// 删除 `parent` 的第 `index` 个孩子（子树节点被孤立但仍留在 arena 中）。
    pub fn remove(&mut self, parent: usize, index: usize) -> N {
        let child = self.nodes[parent].children.remove(index);
        self.nodes[child].parent = None;
        self.nodes[child]
            .value
            .take()
            .expect("removed node must have a value")
    }

    /// 把 `from..from+count` 的孩子移动到 `to` 位置。
    pub fn moveChildren(&mut self, parent: usize, from: usize, to: usize, count: usize) {
        let children = &mut self.nodes[parent].children;
        let from = from.min(children.len());
        let count = count.min(children.len() - from);
        let moved: Vec<usize> = children.drain(from..from + count).collect();
        let target = to.min(children.len());
        children.splice(target..target, moved);
    }

    pub fn children(&self, parent: usize) -> &[usize] {
        &self.nodes[parent].children
    }

    pub fn value(&self, index: usize) -> Option<&N> {
        self.nodes[index].value.as_ref()
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        self.nodes[index].parent
    }

    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    pub fn nodeCount(&self) -> usize {
        self.nodes.iter().filter(|node| node.value.is_some()).count()
    }
}

/// 对齐 `AbstractApplier<T>`：持有树与当前节点路径。
#[derive(Clone, Debug)]
pub struct TreeApplier<N> {
    tree: NodeTree<N>,
    path: Vec<usize>,
}

impl<N> TreeApplier<N> {
    pub fn new(root: N) -> Self {
        let mut tree = NodeTree::new();
        let root_index = tree.insertRoot(root);
        Self {
            tree,
            path: vec![root_index],
        }
    }

    fn current_index(&self) -> usize {
        *self.path.last().expect("applier path is never empty")
    }

    pub fn tree(&self) -> &NodeTree<N> {
        &self.tree
    }
}

impl<N> Applier<N> for TreeApplier<N> {
    fn clear(&mut self) {
        let current = self.current_index();
        while !self.tree.children(current).is_empty() {
            let _ = self.tree.remove(current, 0);
        }
    }

    fn insertTopDown(&mut self, index: usize, instance: N) {
        let parent = self.current_index();
        let inserted = self.tree.insert(parent, index, instance);
        self.path.push(inserted);
    }

    fn insertBottomUp(&mut self, index: usize, instance: N) {
        let parent = self.current_index();
        let _ = self.tree.insert(parent, index, instance);
    }

    fn remove(&mut self, index: usize) -> N {
        self.tree.remove(self.current_index(), index)
    }

    fn r#move(&mut self, from: usize, to: usize, count: usize) {
        self.tree.moveChildren(self.current_index(), from, to, count);
    }

    fn current(&self) -> &N {
        self.tree
            .value(self.current_index())
            .expect("current node must have a value")
    }

    fn up(&mut self) {
        if self.path.len() > 1 {
            self.path.pop();
        }
    }

    fn down(&mut self, index: usize) {
        let current = self.current_index();
        let child = self.tree.children(current)[index];
        self.path.push(child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_down_and_up_navigate_tree() {
        let mut applier = TreeApplier::new("root");
        assert_eq!(*applier.current(), "root");
        applier.insertTopDown(0, "a");
        assert_eq!(*applier.current(), "a");
        applier.insertBottomUp(0, "a0");
        assert_eq!(applier.tree().children(1).len(), 1);
        applier.up();
        assert_eq!(*applier.current(), "root");
        applier.down(0);
        assert_eq!(*applier.current(), "a");
    }

    #[test]
    fn remove_and_move_reorder_children() {
        let mut applier = TreeApplier::new(0_i32);
        applier.insertBottomUp(0, 1);
        applier.insertBottomUp(1, 2);
        applier.insertBottomUp(2, 3);
        let root = 0_usize;
        assert_eq!(applier.tree().children(root).len(), 3);

        applier.r#move(0, 2, 1);
        let order: Vec<i32> = applier.tree().children(root)
            .iter()
            .map(|index| *applier.tree().value(*index).unwrap())
            .collect();
        assert_eq!(order, vec![2, 3, 1]);

        assert_eq!(applier.remove(0), 2);
        assert_eq!(applier.tree().nodeCount(), 3);
    }

    #[test]
    fn clear_removes_all_children() {
        let mut applier = TreeApplier::new("root");
        applier.insertBottomUp(0, "a");
        applier.insertBottomUp(1, "b");
        applier.clear();
        assert!(applier.tree().children(0).is_empty());
        assert_eq!(applier.tree().nodeCount(), 1);
    }
}
