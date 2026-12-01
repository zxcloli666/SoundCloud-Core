use sc_net::Edge;
use sc_net::pro::ProClient;
use sc_net::wreq::Client;

pub fn pro() -> ProClient {
    let client = Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .build()
        .unwrap();
    ProClient::from_client(client, Edge::default())
}
