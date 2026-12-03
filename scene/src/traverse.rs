//! The traversal: from the roots of a tree, what to draw at which level,
//! what to keep, and what to fetch.

use crate::view::View;
use crate::volume::Volume;
use crate::GONE;

/// How a node's children refine it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refine {
    /// The children replace it, all at once: until every child in view
    /// is ready, the node is drawn and they are not.
    Replace,
    /// Like `Replace`, but every sibling must arrive before refinement,
    /// including those outside the view. Panning cannot undo refinement
    /// just because an unready sibling enters the view. Ready siblings
    /// are kept while waiting, and all siblings while refined.
    ReplaceAll,
    /// The children replace it each in its own part: the node is drawn
    /// in the parts whose child is not ready, has no content or is not
    /// there (a terrain tile's quarters). Child `n` is part `n`.
    ReplaceEach,
    /// The children are drawn as well as it: they stand on it, or are
    /// filed under it (landmarks, and the cells of their index).
    Add,
}

/// A node as the tree knows it now.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// What its content and everything under it occupies, if that is
    /// known: a node whose bounds come with its content (a terrain tile
    /// before it arrives) has `None`, and is taken to be in every view.
    pub volume: Option<Volume>,
    /// How wrong it is to draw this node instead of its children, m: it
    /// is refined while this comes to more than the threshold's pixels.
    /// Infinite for a node that is always looked into; 0 at a leaf.
    pub error: f64,
    /// How thick the thickest thing in or under it is, m: once that comes
    /// to less than `GONE` of a pixel, nothing of it is drawn, and none
    /// of it is looked into or fetched. Infinite for the ground.
    pub thickness: f64,
    pub refine: Refine,
    /// How many levels of detail its own content has, finest first: 0
    /// for a node with nothing of its own to draw, 1 for one drawn as it
    /// is. A node refined by replacement has one.
    pub levels: usize,
}

/// Where a node's content, at one level, is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Here and ready to draw.
    Ready,
    /// Here, but not ready to draw: a terrain tile still to be meshed.
    Preparing,
    /// To be fetched, or on its way.
    Missing,
    /// Could not be fetched or read: not asked for again, and not waited
    /// for.
    Failed,
    /// Does not exist: an index has said so.
    Absent,
}

/// A tree of nodes, as a traversal sees it. It need not be in memory:
/// a tree whose nodes arrive with their parents' content answers for
/// what it has.
pub trait Tree {
    type Id: Copy;
    /// What the traversal returns for each node it draws.
    type Draw;
    fn roots(&self, out: &mut Vec<Self::Id>);
    fn node(&self, id: Self::Id) -> Node;
    /// Appends the node's children, in the order of its parts. A node
    /// whose children are not known yet has none.
    fn children(&self, id: Self::Id, out: &mut Vec<Self::Id>);
    /// Where the node's content at `level` is.
    fn status(&self, id: Self::Id, level: usize) -> Status;
    /// The tolerance of each level of a node's content, m: for a node of
    /// one level, its error.
    fn tolerance(&self, id: Self::Id, level: usize) -> f64 {
        let _ = level;
        self.node(id).error
    }
    /// Where a node is before anything of it has arrived, if the tree can
    /// say from its address alone: the traversal then asks for what will
    /// be wanted below a node it is waiting for, without waiting (the
    /// terrain's tiles, judged from where they are).
    fn presumed(&self, id: Self::Id) -> Option<Volume> {
        let _ = id;
        None
    }
    /// What to draw for a node at `level`, drawn in the parts `parts`
    /// (bit `n` for child `n`; all set where it is drawn whole), or
    /// `None` if nothing of it shows.
    fn draw(&self, id: Self::Id, level: usize, parts: u64) -> Option<Self::Draw>;
}

/// A drawing in every part.
pub const WHOLE: u64 = u64::MAX;

/// Content wanted at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want<Id> {
    pub id: Id,
    pub level: usize,
    /// How far below a root it is: wants come coarsest first.
    pub depth: u32,
}

/// Limits on what one traversal takes on.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// No node is refined once this many have been drawn.
    pub draws: usize,
    /// Nothing more is asked for ahead of need once this many things
    /// are to be fetched.
    pub ahead: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { draws: usize::MAX, ahead: usize::MAX }
    }
}

/// What a traversal chose.
#[derive(Debug)]
pub struct Chosen<Id, D> {
    /// In the order the tree's depth-first walk reaches them: a node
    /// refined part by part after its children, any other before them.
    pub draws: Vec<D>,
    /// Nodes looked at whose content is here, drawn or not: these should
    /// be kept.
    pub kept: Vec<Id>,
    /// Content to fetch, most wanted first: coarsest first, and in the
    /// order of the walk within a depth.
    pub fetch: Vec<Want<Id>>,
    /// Content here but to be made ready, in the same order.
    pub prepare: Vec<Want<Id>>,
    /// Whether everything in view is drawn as it should be, or could not
    /// be had. What is asked for ahead of need does not count.
    pub complete: bool,
}

/// Walks `tree` from its roots for `view`: a node is drawn where its
/// error comes to no more than `threshold` pixels at its nearest point,
/// and refined into its children where it comes to more. A node outside
/// the view, or whose thickness comes to less than `GONE` of a pixel, is
/// passed over with everything under it.
pub fn traverse<T: Tree>(tree: &T, view: &View, threshold: f64, limits: Limits) -> Chosen<T::Id, T::Draw> {
    let mut walk = Walk {
        tree,
        view,
        threshold,
        limits,
        children: Vec::new(),
        out: Chosen { draws: Vec::new(), kept: Vec::new(), fetch: Vec::new(), prepare: Vec::new(), complete: true },
    };
    tree.roots(&mut walk.children);
    for n in 0..walk.children.len() {
        let id = walk.children[n];
        let node = tree.node(id);
        if node.refine == Refine::Add || tree.status(id, 0) == Status::Ready {
            walk.visit(id, &node, 0);
        } else if walk.looked(&node).is_some() {
            walk.want(id, 0, 0);
        }
    }
    let mut out = walk.out;
    out.fetch.sort_by_key(|want| want.depth);
    out.prepare.sort_by_key(|want| want.depth);
    out
}

struct Walk<'a, T: Tree> {
    tree: &'a T,
    view: &'a View,
    threshold: f64,
    limits: Limits,
    /// The children of the nodes on the way down, one run after another.
    children: Vec<T::Id>,
    out: Chosen<T::Id, T::Draw>,
}

impl<T: Tree> Walk<'_, T> {
    /// Pixels a metre comes to at a node's nearest point, if it is in
    /// view and not too thin to see: infinite where it is not known
    /// where the node is.
    fn looked(&self, node: &Node) -> Option<f64> {
        let Some(volume) = &node.volume else { return Some(f64::INFINITY) };
        self.looked_at(volume, node.thickness)
    }

    fn looked_at(&self, volume: &Volume, thickness: f64) -> Option<f64> {
        if !self.view.sees(volume) {
            return None;
        }
        let per_metre = self.view.pixels_per_metre(volume);
        (thickness * per_metre >= GONE).then_some(per_metre)
    }

    fn refines(&self, node: &Node, per_metre: f64) -> bool {
        node.error * per_metre > self.threshold
    }

    /// Notes that a node's content at a level is wanted and cannot be
    /// drawn yet, and asks for what will be wanted under it.
    fn want(&mut self, id: T::Id, level: usize, depth: u32) {
        match self.tree.status(id, level) {
            Status::Missing => {
                self.out.complete = false;
                self.out.fetch.push(Want { id, level, depth });
            }
            Status::Preparing => {
                self.out.complete = false;
                self.out.prepare.push(Want { id, level, depth });
            }
            Status::Ready | Status::Failed | Status::Absent => {}
        }
        self.ahead(id, depth);
    }

    /// Asks for the nodes below `id` that will be wanted once it can be
    /// drawn, without waiting for it, judged from where they are, since
    /// what is in them is not known yet. Fetching one level only after
    /// the level above has arrived would cost a round trip per level. A
    /// node the tree cannot yet say exists is asked for all the same.
    fn ahead(&mut self, id: T::Id, depth: u32) {
        let Some(volume) = self.tree.presumed(id) else { return };
        let node = self.tree.node(id);
        let Some(per_metre) = self.looked_at(&volume, node.thickness) else { return };
        if !self.refines(&node, per_metre) {
            return;
        }
        let start = self.children.len();
        self.tree.children(id, &mut self.children);
        for n in start..self.children.len() {
            let child = self.children[n];
            let status = self.tree.status(child, 0);
            if status == Status::Absent || self.out.fetch.len() >= self.limits.ahead {
                continue;
            }
            match status {
                Status::Ready | Status::Preparing => self.out.kept.push(child),
                Status::Missing => self.out.fetch.push(Want { id: child, level: 0, depth: depth + 1 }),
                Status::Failed | Status::Absent => {}
            }
            self.ahead(child, depth + 1);
        }
        self.children.truncate(start);
    }

    /// Draws a node whose content is here, or its children where they
    /// are finer and ready.
    fn visit(&mut self, id: T::Id, node: &Node, depth: u32) {
        if node.refine != Refine::Add {
            self.out.kept.push(id);
        }
        let Some(per_metre) = self.looked(node) else { return };
        let start = self.children.len();
        match node.refine {
            Refine::ReplaceEach => {
                let refine = self.refines(node, per_metre) && self.out.draws.len() < self.limits.draws;
                let mut parts = WHOLE;
                if refine {
                    self.tree.children(id, &mut self.children);
                    let count = self.children.len() - start;
                    if count > 0 {
                        parts = if count >= 64 { WHOLE } else { (1 << count) - 1 };
                    }
                    for n in start..self.children.len() {
                        let child = self.children[n];
                        let part = 1u64.checked_shl((n - start) as u32).unwrap_or(0);
                        match self.tree.status(child, 0) {
                            Status::Absent => {}
                            Status::Ready => {
                                parts &= !part;
                                let node = self.tree.node(child);
                                self.visit(child, &node, depth + 1);
                            }
                            _ => {
                                if self.looked(&self.tree.node(child)).is_some() {
                                    self.want(child, 0, depth + 1);
                                }
                            }
                        }
                    }
                }
                if parts != 0 {
                    self.draw(id, 0, parts);
                }
            }
            Refine::Replace | Refine::ReplaceAll => {
                let mut refine = self.refines(node, per_metre) && self.out.draws.len() < self.limits.draws;
                if refine {
                    self.tree.children(id, &mut self.children);
                    // ReplaceAll makes readiness independent of the frustum.
                    let mut kept = start;
                    for n in start..self.children.len() {
                        let child = self.children[n];
                        if self.tree.status(child, 0) != Status::Absent && (node.refine == Refine::ReplaceAll || self.looked(&self.tree.node(child)).is_some()) {
                            self.children[kept] = child;
                            kept += 1;
                        }
                    }
                    self.children.truncate(kept);
                    refine = kept > start;
                }
                let waiting = |walk: &Self, child| matches!(walk.tree.status(child, 0), Status::Missing | Status::Preparing);
                if !refine {
                    self.draw(id, 0, WHOLE);
                } else if (start..self.children.len()).any(|n| waiting(self, self.children[n])) {
                    self.draw(id, 0, WHOLE);
                    for n in start..self.children.len() {
                        let child = self.children[n];
                        if waiting(self, child) {
                            self.want(child, 0, depth + 1);
                        } else if self.tree.status(child, 0) == Status::Ready {
                            self.out.kept.push(child);
                        }
                    }
                } else {
                    for n in start..self.children.len() {
                        let child = self.children[n];
                        if self.tree.status(child, 0) == Status::Ready {
                            let node = self.tree.node(child);
                            self.visit(child, &node, depth + 1);
                        }
                    }
                }
            }
            Refine::Add => {
                if node.levels > 0 {
                    self.content(id, node, per_metre, depth);
                }
                if self.refines(node, per_metre) {
                    self.tree.children(id, &mut self.children);
                    for n in start..self.children.len() {
                        let child = self.children[n];
                        let node = self.tree.node(child);
                        self.visit(child, &node, depth + 1);
                    }
                }
            }
        }
        self.children.truncate(start);
    }

    /// Draws the level of a node's own content its size asks for, or
    /// until that has arrived the nearest level that has, a coarser one
    /// first; asks for the level wanted, and with nothing here the
    /// coarsest too, which is small and something to draw at once.
    fn content(&mut self, id: T::Id, node: &Node, per_metre: f64, depth: u32) {
        let levels = node.levels;
        let wanted = (0..levels).rev().find(|&n| self.tree.tolerance(id, n) * per_metre <= self.threshold).unwrap_or(0);
        let ready = |n: &usize| self.tree.status(id, *n) == Status::Ready;
        let nearest = (wanted..levels).find(ready).or_else(|| (0..wanted).rev().find(ready));
        if let Some(level) = nearest {
            self.draw(id, level, WHOLE);
        }
        if nearest != Some(wanted) {
            self.want(id, wanted, depth);
            let coarsest = levels - 1;
            if nearest.is_none() && coarsest != wanted && self.tree.status(id, coarsest) == Status::Missing {
                self.out.fetch.push(Want { id, level: coarsest, depth });
            }
        }
    }

    fn draw(&mut self, id: T::Id, level: usize, parts: u64) {
        if let Some(draw) = self.tree.draw(id, level, parts) {
            self.out.draws.push(draw);
        }
    }
}
