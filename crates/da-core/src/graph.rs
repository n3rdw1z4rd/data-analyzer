//! The network: directed links between nodes numbered `0..node_count`.

/// Why a graph couldn't be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// A link names a node that doesn't exist.
    NoSuchNode {
        /// The link's position in the list.
        link: usize,
        /// The node it names.
        node: u32,
        /// How many nodes there are.
        node_count: u32,
    },
    /// More links than a `u32` can number.
    TooManyLinks(usize),
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchNode {
                link,
                node,
                node_count,
            } => {
                write!(
                    f,
                    "link {link} names node {node}, but there are only {node_count} nodes"
                )
            }
            Self::TooManyLinks(n) => write!(f, "{n} links is more than a graph can hold"),
        }
    }
}

impl std::error::Error for GraphError {}

/// Link ids grouped by node (compressed sparse rows): node `n`'s links are
/// `links[offsets[n]..offsets[n + 1]]`. One flat array instead of a `Vec` per
/// node, so it's compact and quick to walk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Rows {
    offsets: Vec<u32>,
    links: Vec<u32>,
}

impl Rows {
    /// Group links by endpoint `end` (0 = source, 1 = target), keeping id order.
    fn build(node_count: u32, links: &[[u32; 2]], end: usize) -> Self {
        let mut offsets = vec![0u32; node_count as usize + 1];
        for l in links {
            offsets[l[end] as usize + 1] += 1;
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        let mut next = offsets.clone();
        let mut grouped = vec![0u32; links.len()];
        for (id, l) in links.iter().enumerate() {
            let slot = &mut next[l[end] as usize];
            grouped[*slot as usize] = id as u32;
            *slot += 1;
        }
        Self {
            offsets,
            links: grouped,
        }
    }

    /// The link ids of one node.
    fn of(&self, node: u32) -> &[u32] {
        let n = node as usize;
        &self.links[self.offsets[n] as usize..self.offsets[n + 1] as usize]
    }
}

/// An immutable directed graph. A link's id is its position in [`Graph::links`].
///
/// ```
/// use da_core::Graph;
///
/// // Node 0 links to nodes 1 and 2.
/// let graph = Graph::new(3, vec![[0, 1], [0, 2]])?;
/// assert_eq!(graph.outgoing(0), [0, 1]); // link ids, not nodes
/// assert_eq!(graph.links()[1], [0, 2]);
/// assert_eq!(graph.incoming(2), [1]);
/// # Ok::<(), da_core::GraphError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    node_count: u32,
    links: Vec<[u32; 2]>,
    outgoing: Rows,
    incoming: Rows,
}

impl Graph {
    /// Build from `[source, target]` pairs. Parallel links and self-links are kept.
    pub fn new(node_count: u32, links: Vec<[u32; 2]>) -> Result<Self, GraphError> {
        if links.len() > u32::MAX as usize {
            return Err(GraphError::TooManyLinks(links.len()));
        }
        for (link, ends) in links.iter().enumerate() {
            if let Some(&node) = ends.iter().find(|&&n| n >= node_count) {
                return Err(GraphError::NoSuchNode {
                    link,
                    node,
                    node_count,
                });
            }
        }
        Ok(Self {
            outgoing: Rows::build(node_count, &links, 0),
            incoming: Rows::build(node_count, &links, 1),
            node_count,
            links,
        })
    }

    /// How many nodes there are.
    pub fn node_count(&self) -> u32 {
        self.node_count
    }

    /// Every link as `[source, target]`, by link id.
    pub fn links(&self) -> &[[u32; 2]] {
        &self.links
    }

    /// Ids of the links leaving `node`, in id order.
    pub fn outgoing(&self, node: u32) -> &[u32] {
        self.outgoing.of(node)
    }

    /// Ids of the links arriving at `node`, in id order.
    pub fn incoming(&self, node: u32) -> &[u32] {
        self.incoming.of(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_both_ways() {
        let g = Graph::new(4, vec![[0, 1], [2, 1], [0, 2], [1, 0]]).unwrap();
        assert_eq!(g.outgoing(0), [0, 2]);
        assert_eq!(g.incoming(1), [0, 1]);
        assert_eq!(g.outgoing(3), [] as [u32; 0]);
        assert_eq!(g.incoming(3), [] as [u32; 0]);
    }

    #[test]
    fn keeps_parallel_and_self_links() {
        let g = Graph::new(2, vec![[0, 1], [0, 1], [1, 1]]).unwrap();
        assert_eq!(g.outgoing(0), [0, 1]);
        assert_eq!(g.incoming(1), [0, 1, 2]);
        assert_eq!(g.outgoing(1), [2]);
    }

    #[test]
    fn rejects_links_to_missing_nodes() {
        let err = Graph::new(2, vec![[0, 1], [0, 2]]).unwrap_err();
        assert_eq!(
            err,
            GraphError::NoSuchNode {
                link: 1,
                node: 2,
                node_count: 2
            }
        );
    }

    #[test]
    fn empty_graphs_work() {
        assert_eq!(Graph::new(0, vec![]).unwrap().node_count(), 0);
    }
}
