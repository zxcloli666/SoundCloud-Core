use std::sync::Arc;

use sc_net::pro::ProClient;
use sc_net::wreq::Client;
use sc_net::{Edge, Hop, Net};

pub type Routes = Arc<dyn Fn(&str) -> Vec<Hop> + Send + Sync>;

#[derive(Clone)]
pub struct Wire {
    pub edge: Edge,
    pub pro: ProClient,
    pub http: Client,
    puts: Routes,
    gets: Routes,
}

impl Wire {
    pub fn of(net: &Net) -> Self {
        let (put_edge, get_edge) = (net.edge().clone(), net.edge().clone());
        Self::routed(
            net.edge().clone(),
            net.pro().clone(),
            net.media_client().clone(),
            Arc::new(move |url| put_edge.media_plan(url)),
            Arc::new(move |url| get_edge.plan(url)),
        )
    }

    pub fn direct(net: &Net) -> Self {
        let get_edge = net.edge().clone();
        Self::routed(
            net.edge().clone(),
            net.pro().clone(),
            net.media_client().clone(),
            Arc::new(|url| vec![Hop::unplanned(url)]),
            Arc::new(move |url| get_edge.plan(url)),
        )
    }

    pub fn routed(edge: Edge, pro: ProClient, http: Client, puts: Routes, gets: Routes) -> Self {
        Self {
            edge,
            pro,
            http,
            puts,
            gets,
        }
    }

    pub fn put_hops(&self, url: &str) -> Vec<Hop> {
        (self.puts)(url)
    }

    pub fn get_hops(&self, url: &str) -> Vec<Hop> {
        (self.gets)(url)
    }
}
