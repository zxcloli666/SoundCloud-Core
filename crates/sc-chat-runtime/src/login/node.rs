use std::sync::Arc;

use sc_chat::Transport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Node {
    Main,
    Star,
}

pub(crate) struct Nodes {
    main: Arc<dyn Transport>,
    star: Option<Arc<dyn Transport>>,
}

impl Nodes {
    pub(crate) fn new(main: Arc<dyn Transport>, star: Option<Arc<dyn Transport>>) -> Self {
        Self { main, star }
    }

    pub(crate) fn order(&self) -> Vec<Node> {
        match self.star {
            Some(_) => vec![Node::Main, Node::Star],
            None => vec![Node::Main],
        }
    }

    pub(crate) fn transport(&self, node: Node) -> &dyn Transport {
        match (node, &self.star) {
            (Node::Star, Some(star)) => star.as_ref(),
            _ => self.main.as_ref(),
        }
    }
}
