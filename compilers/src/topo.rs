use datafactory_format::{Graph, NodeId};
use std::collections::{HashMap, VecDeque};

pub fn topo_order(graph: &Graph) -> Vec<NodeId> {
    let mut indegree: HashMap<&str, usize> = HashMap::new();
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in graph.nodes.keys() {
        indegree.insert(id, 0);
        adjacency.insert(id, Vec::new());
    }
    for belt in &graph.belts {
        *indegree.entry(belt.to.node.as_str()).or_insert(0) += 1;
        adjacency
            .entry(belt.from.node.as_str())
            .or_default()
            .push(belt.to.node.as_str());
    }
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    queue.make_contiguous().sort();
    let mut order = Vec::new();
    while let Some(id) = queue.pop_front() {
        order.push(id.to_string());
        let mut nexts = adjacency[id].clone();
        nexts.sort();
        for next in nexts {
            let deg = indegree.get_mut(next).unwrap();
            *deg -= 1;
            if *deg == 0 {
                let pos = queue.iter().position(|&q| q > next).unwrap_or(queue.len());
                queue.insert(pos, next);
            }
        }
    }
    order
}
