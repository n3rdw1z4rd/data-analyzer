//! A network as people know it: named nodes, links with a strength, and columns
//! of details about the nodes.

use crate::generate::PlantedNetwork;
use crate::graph::Graph;

/// A graph and what is known about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    /// Which nodes are linked.
    pub graph: Graph,
    /// Each node's name, unique and stable: the same thing gets the same name
    /// every time it's imported.
    pub names: Vec<String>,
    /// Each link's strength, 0 or more. Only the order matters for drawing.
    pub strength: Vec<f32>,
    /// Details about the nodes.
    pub columns: Vec<Column>,
}

/// One detail about every node.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// What the detail is called.
    pub name: String,
    /// One value per node.
    pub values: Values,
}

/// A column's values, all of one type.
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// Numbers. `None` is unknown.
    Number(Vec<Option<f64>>),
    /// Words. Empty is unknown.
    Text(Vec<String>),
}

impl Values {
    /// How many values there are.
    pub fn len(&self) -> usize {
        match self {
            Self::Number(v) => v.len(),
            Self::Text(v) => v.len(),
        }
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// One node's value, as shown to people. Empty if it's unknown.
    pub fn show(&self, node: u32) -> String {
        match self {
            Self::Number(v) => v[node as usize].map_or(String::new(), |n| n.to_string()),
            Self::Text(v) => v[node as usize].clone(),
        }
    }
}

impl Network {
    /// Put a network together, checking that every part has the right length.
    pub fn new(
        graph: Graph,
        names: Vec<String>,
        strength: Vec<f32>,
        columns: Vec<Column>,
    ) -> Result<Self, String> {
        let nodes = graph.node_count() as usize;
        if names.len() != nodes {
            return Err(format!("{nodes} nodes but {} names", names.len()));
        }
        if strength.len() != graph.links().len() {
            let links = graph.links().len();
            return Err(format!("{links} links but {} strengths", strength.len()));
        }
        if strength.iter().any(|s| !s.is_finite() || *s < 0.0) {
            return Err("a link's strength must be a number, 0 or more".into());
        }
        if let Some(c) = columns.iter().find(|c| c.values.len() != nodes) {
            let found = c.values.len();
            return Err(format!("{nodes} nodes but {found} values of {:?}", c.name));
        }
        Ok(Self {
            graph,
            names,
            strength,
            columns,
        })
    }

    /// How many links a node has, in and out.
    pub fn degree(&self, node: u32) -> usize {
        self.graph.outgoing(node).len() + self.graph.incoming(node).len()
    }
}

impl From<PlantedNetwork> for Network {
    /// Nodes are named by number, and their community becomes a column.
    fn from(planted: PlantedNetwork) -> Self {
        let community = planted.community.iter().map(u32::to_string).collect();
        Self {
            names: (0..planted.graph.node_count())
                .map(|n| n.to_string())
                .collect(),
            graph: planted.graph,
            strength: planted.strength,
            columns: vec![Column {
                name: "community".into(),
                values: Values::Text(community),
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::Planted;

    #[test]
    fn checks_that_lengths_agree() {
        let graph = || Graph::new(2, vec![[0, 1]]).unwrap();
        let names = || vec!["a".to_string(), "b".to_string()];
        let column = |n| Column {
            name: "x".into(),
            values: Values::Number(vec![None; n]),
        };
        assert!(Network::new(graph(), names(), vec![1.0], vec![column(2)]).is_ok());
        assert!(Network::new(graph(), vec![], vec![1.0], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![f32::NAN], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![-1.0], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![1.0], vec![column(3)]).is_err());
    }

    #[test]
    fn generated_networks_keep_their_communities() {
        let settings = Planted {
            nodes: 50,
            links: 100,
            communities: 3,
            ..Planted::default()
        };
        let planted = settings.generate().unwrap();
        let network = Network::from(planted.clone());
        assert_eq!(network.names[7], "7");
        let shown = network.columns[0].values.show(49);
        assert_eq!(shown, planted.community[49].to_string());
    }
}
